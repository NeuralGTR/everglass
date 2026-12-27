//! Popups, menus and tooltips: opened, placed and closed by the runtime, so apps keep no state for them.

use accesskit::Role;
use kurbo::{Point, Rect, Size};

use crate::app::{App, Effect};
use crate::el::{Act, Anchor, El, Kind, Side, text};
use crate::input::{Input, Key, Mods};
use crate::runtime::{Drive, Node, Runtime, focusable, pressable};

/// An open popup.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Open {
    /// Where the pointer was, for the other mouse button's.
    pub at: Option<Point>,
}

/// A tooltip that is due or shown.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tip {
    id: u64,
    from: f64,
    pub shown: bool,
}

const TIP_AFTER: f64 = 0.5;
const GAP: f64 = 6.0;
const EDGE: f64 = 8.0;

/// Makes it give way to the room there is, but for a line at least.
fn no_taller<M>(el: &mut El<M>, room: f64) {
    let own = el.style.max_size.height;
    let own = if own.is_auto() { f32::MAX } else { own.into_raw().value() };
    el.style.max_size.height = taffy::prelude::length(own.min(room.max(44.0) as f32));
}

impl Tip {
    pub fn due(&self) -> Option<f64> {
        (!self.shown).then_some(self.from + TIP_AFTER)
    }
}

/// What the menu of a text was opened on.
#[derive(Default)]
pub(crate) struct MenuFor {
    /// A link, with its address.
    link: Option<(u64, String)>,
    /// What was selected, in one line.
    words: Option<String>,
}

/// A text without its line breaks, when there is anything in it.
fn one_line(text: &str) -> Option<String> {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!words.is_empty()).then_some(words)
}

impl<A: App> Runtime<A> {
    /// Adds the popup and tooltip an element has open to its children.
    pub(crate) fn add_popup(&mut self, id: u64, el: &El<A::Msg>, children: &mut Vec<El<A::Msg>>) {
        if let (Some(p), Some(open)) = (&el.popup, self.states.get(&id).and_then(|s| s.open)) {
            let mut popup = (p.make)().layer();
            popup.key.get_or_insert_with(|| "popup".into());
            popup.role.get_or_insert(Role::Menu);
            popup.anchor = Some(open.at.map_or(Anchor::Side(p.side, p.end), Anchor::At));
            if let Some(room) = self.states.get(&id).and_then(|s| s.popup_room).filter(|_| p.fits) {
                no_taller(&mut popup, room);
            }
            children.push(popup);
        }
        if el.popup.is_none()
            && let Some(Open { at: Some(at) }) = self.states.get(&id).and_then(|s| s.open)
        {
            let mut menu = self.text_menu(id, el);
            menu.anchor = Some(Anchor::At(at));
            children.push(menu);
        }
        if let Some(make) = el.suggests.as_ref().filter(|_| self.suggesting == Some(id)) {
            let state = self.states.get(&id);
            let (on, place) = state.map_or((None, Rect::ZERO), |s| (s.option, s.place));
            if let Some(mut list) = make() {
                mark_option(&mut list, &mut 0, on);
                list.key.get_or_insert_with(|| "suggestions".into());
                list.style.min_size.width = taffy::prelude::length(place.width() as f32);
                // It never covers the field: it is as tall as there is room below or above it.
                let room = (self.env.size.height - place.y1).max(place.y0) - GAP - EDGE;
                no_taller(&mut list, room);
                (list.layer, list.beside, list.anchor) = (true, true, Some(Anchor::Side(Side::Below, false)));
                children.push(list);
            }
        }
        if let (Some(words), Some(_)) = (&self.tip_words(el), self.tip.filter(|t| t.shown && t.id == id)) {
            let t = &self.env.theme;
            let mut tip = text(words.clone())
                .key("tooltip")
                .role(Role::Tooltip)
                .layer()
                .font_size(12.5)
                .px(9.0)
                .py(5.0)
                .radius(7.0)
                .fill(t.text)
                .color(t.background);
            tip.passive = true;
            tip.style.max_size.width = taffy::prelude::length(280.0_f32);
            tip.anchor = Some(Anchor::Side(Side::Below, false));
            children.push(tip);
        }
    }

    /// What its tooltip says. A line that is cut has all of its words there; it only gets a tip while it is.
    fn tip_words(&self, el: &El<A::Msg>) -> Option<String> {
        el.tooltip.clone().or_else(|| match &el.kind {
            Kind::Text(spans) if el.look.cut.is_some() && !el.secret => Some(crate::el::said(spans)),
            _ => None,
        })
    }

    pub(crate) fn adopt_popup(&mut self, owner: usize) {
        let id = self.nodes[owner].id;
        for k in self.nodes[owner].children.clone() {
            if self.nodes[k].el.anchor.is_some() && !self.nodes[k].el.passive && !self.nodes[k].el.beside {
                self.nodes[k].popup_of = Some(id);
                self.any_front = true;
            }
        }
    }

    /// Remembers how much room there is beside the owner of a popup that wants to fit there. The popup is made once more
    /// when it was made for another.
    pub(crate) fn learn_room(&mut self, i: usize, anchor: Anchor) {
        let Some(p) = self.nodes[i].parent.filter(|_| self.nodes[i].popup_of.is_some()) else { return };
        let Some(popup) = self.nodes[p].el.popup.as_ref().filter(|p| p.fits) else { return };
        let window = self.env.size.height;
        let room = match anchor {
            Anchor::Side(Side::Above | Side::Below, _) => {
                let beside = popup.beside.as_ref().and_then(|key| self.up(p, |n| n.el.key.as_ref() == Some(key))).unwrap_or(p);
                let by = self.nodes[beside].rect.intersect(self.nodes[beside].clip);
                by.y0.max(window - by.y1) - popup.room.map_or(GAP, |r| r.0) - EDGE
            }
            _ => window - 2.0 * EDGE,
        };
        let id = self.nodes[p].id;
        if let Some(s) = self.states.get_mut(&id).filter(|s| s.popup_room != Some(room)) {
            s.popup_room = Some(room);
            self.dirty = true;
        }
    }

    /// Where a popup goes: next to its owner, on the side with room, and always inside the window.
    pub(crate) fn anchored(&self, i: usize, anchor: Anchor, size: Size) -> Point {
        let owner = self.nodes[i].parent;
        // What a popup says about its place is said by its owner. Tips and suggestions say nothing.
        let popup = owner.and_then(|p| self.nodes[p].el.popup.as_ref()).filter(|_| self.nodes[i].popup_of.is_some());
        let beside = popup.and_then(|p| p.beside.as_ref()).zip(owner);
        let owner = beside.and_then(|(key, p)| self.up(p, |n| n.el.key.as_ref() == Some(key))).or(owner);
        let owner = owner.map_or(Rect::ZERO, |p| self.nodes[p].rect.intersect(self.nodes[p].clip));
        let own = popup.and_then(|p| p.room);
        let (away, inwards) = own.unwrap_or((GAP, 0.0));
        let window = self.env.size;
        let rtl = self.env.right_to_left;
        let middle = self.nodes[i].el.passive;
        let (mut x, mut y) = match anchor {
            Anchor::At(p) => {
                let left = rtl || p.x + size.width > window.width - EDGE;
                let up = p.y + size.height > window.height - EDGE && p.y > window.height / 2.0;
                (if left { p.x - size.width } else { p.x }, if up { p.y - size.height } else { p.y })
            }
            Anchor::Side(side @ (Side::Below | Side::Above), end) => {
                let (below, above) = (owner.y1 + away, owner.y0 - away - size.height);
                let fits_below = below + size.height <= window.height - EDGE;
                let y = match side {
                    Side::Above if above >= EDGE || !fits_below => above,
                    Side::Below if !fits_below && above >= EDGE => above,
                    _ => below,
                };
                let x = match () {
                    () if middle => owner.center().x - size.width / 2.0,
                    () if rtl != end => owner.x1 - inwards - size.width,
                    () => owner.x0 + inwards,
                };
                (x, y)
            }
            Anchor::Side(side, end) => {
                // Menus in menus are closer.
                let away = own.map_or(GAP / 2.0, |o| o.0);
                let (right, left) = (owner.x1 + away, owner.x0 - away - size.width);
                let wants_right = (side == Side::After) != rtl;
                let fits_right = right + size.width <= window.width - EDGE;
                let x = if wants_right && (fits_right || left < EDGE) || left < EDGE && fits_right { right } else { left };
                (x, if end { owner.y1 - inwards - size.height } else { owner.y0 + inwards })
            }
        };
        x = x.min(window.width - EDGE - size.width).max(EDGE.min(window.width - size.width).max(0.0));
        y = y.min(window.height - EDGE - size.height).max(EDGE.min(window.height - size.height).max(0.0));
        Point::new(x.round(), y.round())
    }

    /// Cut, copy, paste and select all, for a text that has no menu of its own.
    fn text_menu(&self, id: u64, el: &El<A::Msg>) -> El<A::Msg> {
        let words = self.shared.borrow().app.text_menu(&self.env);
        let state = self.states.get(&id);
        let (writes, some, secret) = match &el.kind {
            Kind::Input { value, .. } => {
                let some = state.is_some_and(|s| !s.edit.range(value).is_empty());
                (el.input.is_some() || el.commit.is_some(), some, el.secret)
            }
            Kind::Code { .. } => (el.input.is_some(), state.is_some_and(|s| !s.code.range().is_empty()), el.secret),
            _ => (false, self.selected.is_some(), false),
        };
        let line = |act, name: &str, on: bool| {
            let mut line = crate::ui::line(&self.env.theme, name).disabled(!on);
            line.act = Some(act);
            line
        };
        let instead = self.instead(id);
        let wrong = self.misspelled_word(id).is_some();
        let link = self.menu_for.link.is_some();
        // What isn't written or selected in has nothing but its links.
        let text = !matches!(el.kind, Kind::Text(_)) || some;
        let look = self.menu_for.words.as_ref().filter(|_| cfg!(target_os = "macos")).map(|t| {
            let short: String = t.chars().take(30).collect();
            words.look_up.replace("{text}", &short)
        });
        crate::ui::menu(&self.env.theme)
            .layer()
            .key("text-menu")
            .min_w(140.0)
            .children(instead.iter().enumerate().map(|(n, word)| line(Act::Instead(n), word, true)))
            .maybe(wrong.then(|| line(Act::Learn, &words.learn, true)))
            .maybe(wrong.then(|| crate::ui::divider(&self.env.theme)))
            .maybe(look.map(|name| line(Act::LookUp, &name, true)))
            .maybe(link.then(|| line(Act::OpenLink, &words.open_link, true)))
            .maybe(link.then(|| line(Act::CopyLink, &words.copy_link, true)))
            .maybe((writes && !secret).then(|| line(Act::Cut, &words.cut, some)))
            .maybe((!secret && text).then(|| line(Act::Copy, &words.copy, some)))
            .maybe((writes || el.on_text.is_some()).then(|| line(Act::Paste, &words.paste, true)))
            .maybe((text || !link).then(|| line(Act::All, &words.all, true)))
    }

    /// Opens it on the text at a place, with the word there selected when nothing was.
    pub(crate) fn text_menu_at(&mut self, at: Point) {
        self.refresh();
        let Some(hit) = self.hit(at) else { return };
        self.menu_for = MenuFor { link: self.web_link_at(at), words: None };
        let field = |n: &Node<A::Msg>| matches!(n.el.kind, Kind::Input { .. } | Kind::Code { .. }) && !n.disabled;
        let i = match () {
            () if field(&self.nodes[hit]) => {
                let id = self.nodes[hit].id;
                self.focused = Some(id);
                let o = self.text_origin(hit);
                if let (Kind::Input { value, .. }, Some(page), Some(s)) =
                    (&self.nodes[hit].el.kind, &self.nodes[hit].page, self.states.get_mut(&id))
                    && s.edit.range(value).is_empty()
                {
                    s.edit.selection = crate::page::Selected::word_at(page, (at.x - o.x) as f32, (at.y - o.y) as f32);
                }
                hit
            }
            // A link is pressed as a whole, so no word of it gets selected.
            () if self.menu_for.link.is_some() => hit,
            () if self.selectable(hit) => {
                if self.selection_in(hit).is_none_or(|s| s.is_collapsed()) {
                    self.start_selecting(at, 2);
                }
                hit
            }
            // The keys go to it, so it can be pasted in.
            () => match self.up(hit, |n| n.el.on_text.is_some() && !n.disabled) {
                Some(i) => i,
                None => return,
            },
        };
        self.redraw = true;
        self.menu_for.words = self.to_look_up(i);
        self.ask_instead(i);
        self.toggle_popup(self.nodes[i].id, Some(at));
    }

    /// The link here and its address. One that isn't the web's says nothing outside of the app.
    fn web_link_at(&self, at: Point) -> Option<(u64, String)> {
        let (i, link) = self.link(self.link_at(at)?)?;
        let web = ["https://", "http://"].iter().any(|s| link.url.starts_with(s));
        (web && self.up(i, |n| n.disabled).is_none()).then(|| (link.id, link.url.clone()))
    }

    /// The selected words in one line, for the system's dictionary. Nothing secret.
    fn to_look_up(&self, i: usize) -> Option<String> {
        let id = self.nodes[i].id;
        let text = match &self.nodes[i].el.kind {
            _ if self.nodes[i].secret => return None,
            Kind::Input { value, .. } => value[self.states.get(&id)?.edit.range(value)].to_owned(),
            Kind::Code { value, .. } => value.get(self.states.get(&id)?.code.range())?.to_owned(),
            _ => self.selected_text(),
        };
        one_line(&text)
    }

    /// What [`Does::Speak`](crate::Does::Speak) reads: the selected text, or else all of the field. Nothing secret.
    pub(crate) fn to_speak(&self) -> Option<String> {
        if self.selected.is_some() {
            return Some(self.selected_text()).filter(|t| !t.trim().is_empty());
        }
        let id = self.focused?;
        let n = &self.nodes[self.index(id)?];
        let (value, r) = match &n.el.kind {
            _ if n.secret => return None,
            Kind::Input { value, .. } => (value.as_str(), self.states.get(&id)?.edit.range(value)),
            Kind::Code { value, .. } => (&**value, self.states.get(&id)?.code.range()),
            _ => return None,
        };
        let text = if r.is_empty() { value } else { value.get(r)? };
        (!text.trim().is_empty()).then(|| text.to_owned())
    }

    pub(crate) fn act(&mut self, act: Act) {
        self.close_popups();
        // The keyboard goes back to the text.
        self.refresh();
        let keys = match act {
            Act::Copy if self.selected.is_some() => {
                let words = self.selected_text();
                return self.effect(Effect::Copy(words));
            }
            Act::All if self.selected.is_some() => return self.select_all(None),
            Act::OpenLink => {
                return self.menu_for.link.take().into_iter().for_each(|(id, _)| self.follow_link(id));
            }
            Act::CopyLink => {
                return self.menu_for.link.take().into_iter().for_each(|(_, url)| self.effect(Effect::Copy(url)));
            }
            Act::Learn => return self.learn_word(),
            Act::LookUp => return self.menu_for.words.take().into_iter().for_each(|w| self.effect(Effect::LookUp(w))),
            Act::Cut => "primary+x",
            Act::Copy => "primary+c",
            Act::Paste => "primary+v",
            Act::All => "primary+a",
            Act::Does(what) => {
                self.leave_bar();
                return self.does(what);
            }
            Act::Instead(n) => {
                let word = self.focused.and_then(|id| self.instead(id).get(n).cloned());
                return word.into_iter().for_each(|w| self.handle(Input::Text(w)));
            }
        };
        if let Some((key, mods)) = Key::parse(keys) {
            self.handle(Input::Key { key, mods });
        }
    }

    pub(crate) fn toggle_popup(&mut self, owner: u64, at: Option<Point>) {
        let Some(s) = self.states.get_mut(&owner) else { return };
        s.open = if s.open.is_some() && at.is_none() { None } else { Some(Open { at }) };
        if s.open.is_some() && !self.opened.contains(&owner) {
            self.opened.push(owner);
        }
        self.tip = None;
        self.dirty = true;
    }

    pub(crate) fn close_popup(&mut self, owner: u64) {
        if let Some(s) = self.states.get_mut(&owner) {
            s.open = None;
            self.dirty = true;
        }
    }

    pub(crate) fn close_popups(&mut self) {
        for s in self.states.values_mut().filter(|s| s.open.is_some()) {
            s.open = None;
            self.dirty = true;
        }
    }

    /// A press outside what is in front closes it. True when that is all the press did.
    pub(crate) fn press_outside(&mut self, at: Point) -> bool {
        if self.hit(at).is_some_and(|i| self.up(i, |n| n.el.beside).is_some()) {
            return false;
        }
        let mut closed = false;
        while let Some(f) = self.front() {
            if self.nodes[f].rect.contains(at) {
                return false;
            }
            match (self.nodes[f].popup_of, self.nodes[f].el.dismiss.clone()) {
                (Some(owner), _) => {
                    self.close_popup(owner);
                    self.refresh();
                    closed = true;
                }
                (None, Some(m)) if !closed => {
                    self.send(m);
                    return true;
                }
                _ => return true,
            }
        }
        closed
    }

    /// Who asked about presses that are neither in them nor in what they opened, such as the one here.
    pub(crate) fn outside_of(&self, at: Point) -> Vec<u64> {
        let hit = self.hit(at);
        let within = |id: u64| hit.is_some_and(|h| self.up(h, |n| n.id == id).is_some());
        self.nodes.iter().filter(|n| n.el.outside.is_some() && !within(n.id)).map(|n| n.id).collect()
    }

    pub(crate) fn tell_outside(&mut self, ids: &[u64]) {
        let told: Vec<A::Msg> = ids.iter().filter_map(|id| self.nodes[self.index(*id)?].el.outside.clone()).collect();
        told.into_iter().for_each(|m| self.send(m));
    }

    /// Something changed its size under the pointer, which stayed where it is.
    pub(crate) fn tell_sizes(&mut self) {
        let mut told = Vec::new();
        for n in &self.nodes {
            let Some(f) = &n.el.on_point else { continue };
            let size = crate::runtime::inner(n).size();
            if let Some((_, was)) = self.states.get_mut(&n.id).and_then(|s| s.pointed.as_mut())
                && *was != size
            {
                *was = size;
                told.extend(self.states.get(&n.id).map(|s| f(s.pointed)));
            }
        }
        told.into_iter().for_each(|m| self.send(m));
    }

    /// Tells who asked where the pointer is over them.
    pub(crate) fn tell_points(&mut self) {
        let mut told = Vec::new();
        for i in 0..self.nodes.len() {
            let Some(f) = self.nodes[i].el.on_point.clone() else { continue };
            let id = self.nodes[i].id;
            let at = self.pointer.filter(|_| self.hover_within(id)).map(|p| {
                let inside = crate::runtime::inner(&self.nodes[i]);
                (p - inside.origin().to_vec2(), inside.size())
            });
            if let Some(s) = self.states.get_mut(&id)
                && s.pointed != at
            {
                s.pointed = at;
                told.push(f(at));
            }
        }
        told.into_iter().for_each(|m| self.send(m));
    }

    /// The pointer went somewhere else: tells who asked, opens submenus and starts the wait for a tooltip.
    pub(crate) fn hover_changed(&mut self) {
        let mut told = Vec::new();
        for i in 0..self.nodes.len() {
            let Some(f) = self.nodes[i].el.on_hover.clone() else { continue };
            let id = self.nodes[i].id;
            let on = self.hover_within(id);
            if let Some(s) = self.states.get_mut(&id)
                && s.hovered != on
            {
                s.hovered = on;
                told.push(f(on));
            }
        }
        let over = self.hover.and_then(|h| self.index(h));
        if let Some(i) = over.and_then(|i| self.up(i, |n| pressable(n) && !n.disabled))
            && let Some(menu) = self.up(i, |n| n.popup_of.is_some()).filter(|m| *m != i)
        {
            let id = self.nodes[i].id;
            let others: Vec<u64> = (0..self.nodes.len())
                .filter(|k| self.nodes[*k].id != id && self.up(*k, |n| n.popup_of.is_some()) == Some(menu))
                .map(|k| self.nodes[k].id)
                .filter(|k| self.states.get(k).is_some_and(|s| s.open.is_some()))
                .collect();
            for o in others {
                self.close_popup(o);
            }
            if self.nodes[i].el.popup.is_some() && self.states.get(&id).is_some_and(|s| s.open.is_none()) {
                self.toggle_popup(id, None);
            }
        }
        let tip = over
            .and_then(|i| self.up(i, |n| n.el.tooltip.is_some()).or(Some(i).filter(|i| self.nodes[*i].short)))
            .map(|i| self.nodes[i].id);
        self.wait_for_tip(tip.filter(|_| !self.env.touch));
        for m in told {
            self.send(m);
        }
    }

    fn wait_for_tip(&mut self, id: Option<u64>) {
        if self.tip.map(|t| t.id) != id {
            self.dirty |= self.tip.is_some_and(|t| t.shown);
            self.tip = id.map(|id| Tip { id, from: self.now, shown: false });
        }
    }

    pub(crate) fn show_tip(&mut self) {
        if let Some(t) = &mut self.tip
            && !t.shown
            && self.now >= t.from + TIP_AFTER
        {
            t.shown = true;
            self.dirty = true;
        }
    }

    pub(crate) fn focus_by_key(&mut self, id: u64) {
        Drive::focus(self, id);
        self.focus_shown = true;
        self.wait_for_tip(self.index(id).filter(|i| self.nodes[*i].el.tooltip.is_some()).map(|_| id));
    }

    /// The field with the keyboard that has something to suggest, and may.
    pub(crate) fn suggester(&self) -> Option<usize> {
        let i = self.index(self.focused?)?;
        (self.nodes[i].el.suggests.is_some() && !self.nodes[i].disabled && !self.states.get(&self.nodes[i].id)?.hushed).then_some(i)
    }

    pub(crate) fn hush(&mut self, field: u64, yes: bool) {
        if let Some(s) = self.states.get_mut(&field) {
            (s.hushed, s.option) = (yes, None);
            self.dirty = true;
        }
    }

    /// What can be pressed in what a field suggests.
    pub(crate) fn options(&self, field: usize) -> Vec<usize> {
        let Some(list) = self.nodes[field].children.iter().copied().find(|c| self.nodes[*c].el.beside) else { return Vec::new() };
        (0..self.nodes.len())
            .filter(|i| self.nodes[*i].el.press.is_some() && self.up(*i, |n| n.id == self.nodes[list].id).is_some())
            .collect()
    }

    /// Up, Down, Enter and Escape while a field suggests something. True when it took the key.
    pub(crate) fn key_in_suggestions(&mut self, key: &Key) -> bool {
        let Some(id) = self.focused else { return false };
        let Some(i) = self.index(id).filter(|i| self.nodes[*i].el.suggests.is_some()) else { return false };
        let all = self.options(i);
        let on = self.states.get(&id).and_then(|s| s.option);
        match key {
            Key::Down if self.states.get(&id).is_some_and(|s| s.hushed) => self.hush(id, false),
            Key::Down | Key::Up if !all.is_empty() => {
                let to = match (key, on) {
                    (Key::Down, None) => 0,
                    (Key::Down, Some(o)) => (o + 1) % all.len(),
                    (_, Some(o)) if o > 0 => o - 1,
                    _ => all.len() - 1,
                };
                if let Some(s) = self.states.get_mut(&id) {
                    s.option = Some(to);
                }
                self.dirty = true;
                self.refresh();
                let option = self.index(id).and_then(|i| self.options(i).get(to).map(|o| self.nodes[*o].id));
                option.into_iter().for_each(|o| Drive::reveal(self, o));
            }
            Key::Enter if let Some(o) = on.and_then(|o| all.get(o)) => self.press(*o),
            Key::Escape if !all.is_empty() => self.hush(id, true),
            _ => return false,
        }
        true
    }

    /// Arrows, first letters and the like in an open menu. True when it took the key.
    pub(crate) fn key_in_popup(&mut self, key: &Key, mods: Mods) -> bool {
        let Some(f) = self.front().filter(|f| self.nodes[*f].popup_of.is_some()) else { return false };
        let in_field = self.focused.and_then(|id| self.index(id)).is_some_and(|i| matches!(self.nodes[i].el.kind, Kind::Input { .. }));
        let owner = self.nodes[f].popup_of.unwrap_or_default();
        let order: Vec<u64> = self.focus_order();
        let on = self.focused.and_then(|id| order.iter().position(|o| *o == id));
        let count = order.len();
        let submenu = |rt: &Self| rt.focused.and_then(|id| rt.index(id)).filter(|i| rt.nodes[*i].el.popup.is_some());
        let go = match key {
            Key::Down if count > 0 => Some(on.map_or(0, |a| (a + 1) % count)),
            Key::Up if count > 0 => Some(on.map_or(count - 1, |a| (a + count - 1) % count)),
            Key::Home if count > 0 && !in_field => Some(0),
            Key::End if count > 0 && !in_field => Some(count - 1),
            Key::Right if submenu(self).is_some() && !in_field => {
                let id = self.focused.unwrap_or_default();
                self.toggle_popup(id, None);
                self.refresh();
                Some(0)
            }
            Key::Left if self.index(owner).is_some_and(|o| self.up(o, |n| n.popup_of.is_some()).is_some()) && !in_field => {
                self.close_popup(owner);
                self.refresh();
                self.focus_shown = true;
                return true;
            }
            Key::Char(c) if !in_field && *c != ' ' && mods == Mods::default() && count > 0 => {
                let from = on.map_or(0, |a| a + 1);
                let starts = |id: &u64| self.index(*id).is_some_and(|i| self.name(i).to_lowercase().starts_with(*c));
                (0..count).map(|k| (from + k) % count).find(|k| starts(&order[*k]))
            }
            _ => None,
        };
        let Some(to) = go else { return false };
        if let Some(id) = self.focus_order().get(to).copied()
            && (self.link(id).is_some() || self.index(id).is_some_and(|i| focusable(&self.nodes[i])))
        {
            self.focus_by_key(id);
        }
        true
    }
}

/// Shows which one the arrow keys are on, and keeps Tab from going through them.
fn mark_option<M>(el: &mut El<M>, nth: &mut usize, on: Option<usize>) {
    if el.press.is_some() {
        let here = on == Some(*nth);
        *nth += 1;
        (el.focus, el.checked) = (Some(false), Some(here));
        if here {
            el.look.fill = el.look.hover_fill.or(el.look.fill);
            el.look.color = el.look.hover_color.or(el.look.color);
        }
    }
    el.children.iter_mut().for_each(|c| mark_option(c, nth, on));
}
