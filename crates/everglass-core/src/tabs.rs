use std::rc::Rc;

use accesskit::Role;
use peniko::Color;

use crate::app::Env;
use crate::el::{El, row, text};
use crate::input::Key;
use crate::ui::{Glyph, icon_button, quiet};

/// A row of tabs that scrolls when they don't fit, keeps the one that is on in sight, and lets them be closed and
/// carried to another place.
///
/// The keyboard goes to the row as one. The arrow keys, Home and End go from tab to tab, Delete closes the one that is
/// on, and with Alt the arrow keys move it.
pub struct Tabs<M> {
    tabs: Vec<(String, String)>,
    on: usize,
    press: Rc<dyn Fn(usize) -> M>,
    close: Option<Rc<dyn Fn(usize) -> M>>,
    moved: Option<Rc<dyn Fn(usize, usize) -> M>>,
    close_word: String,
}

impl<M: 'static> Tabs<M> {
    /// Each tab with its own key, which stays when it moves, and its name. `on` counts from 0.
    pub fn new(tabs: impl IntoIterator<Item = (String, String)>, on: usize, press: impl Fn(usize) -> M + 'static) -> Self {
        let tabs = tabs.into_iter().collect();
        Self { tabs, on, press: Rc::new(press), close: None, moved: None, close_word: "Close".into() }
    }
    /// Every tab gets a button that closes it, seen when the pointer is near.
    pub fn on_close(mut self, f: impl Fn(usize) -> M + 'static) -> Self {
        self.close = Some(Rc::new(f));
        self
    }
    /// Tabs can be carried: from which place, and to which it is moved in the order without it.
    pub fn on_move(mut self, f: impl Fn(usize, usize) -> M + 'static) -> Self {
        self.moved = Some(Rc::new(f));
        self
    }
    /// What the button that closes says before the name of its tab, for another language.
    pub fn close_word(mut self, word: impl Into<String>) -> Self {
        self.close_word = word.into();
        self
    }

    /// The tabs as an element.
    #[track_caller]
    pub fn view(self, env: &Env) -> El<M> {
        let (t, right_to_left) = (&env.theme, env.right_to_left);
        let Self { tabs, on, press, close, moved, close_word } = self;
        let count = tabs.len();
        let active = tabs.get(on).map(|t| t.0.clone());
        let order: Rc<Vec<String>> = Rc::new(tabs.iter().map(|t| t.0.clone()).collect());
        let each: Vec<_> = tabs
            .into_iter()
            .enumerate()
            .map(|(i, (key, name))| {
                let mut tab = row()
                    .key(key.clone())
                    .center()
                    .gap(4.0)
                    .min_h(30.0)
                    .px(12.0)
                    .radius(7.0)
                    .target()
                    .fixed()
                    .group()
                    .role(Role::Tab)
                    .label(name.clone())
                    .checked(i == on)
                    .focusable(false)
                    .when(i == on, |r| r.fill(t.raised).shadow(1.0, 3.0, Color::BLACK.with_alpha(0.18)))
                    .when(i != on, |r| r.hover_fill(quiet(t)))
                    .on_press(press(i))
                    .child(text(name.clone()).weight(550.0).truncate().max_w(220.0));
                if let Some(f) = &close {
                    let button = icon_button(t, Glyph::Close.icon(), format!("{close_word} {name}"), f(i));
                    tab = tab.pe(4.0).child(button.focusable(false).size(24.0, 24.0).on_approach());
                }
                if let Some(f) = moved.clone() {
                    let order = order.clone();
                    tab = tab.carries(key).takes(move |c| {
                        let from = order.iter().position(|k| *k == c.what)?;
                        let to = i + usize::from(c.part.x >= 0.5);
                        let to = if to > from { to - 1 } else { to };
                        (to != from).then(|| f(from, to))
                    });
                }
                tab
            })
            .collect();
        let bar = row().scroll_x().gap(2.0).role(Role::TabList).focusable(count > 0).children(each).on_key(move |k, mods| {
            let last = count.checked_sub(1)?;
            let to = match k {
                Key::Right if !right_to_left => (on + 1).min(last),
                Key::Left if right_to_left => (on + 1).min(last),
                Key::Left | Key::Right => on.saturating_sub(1),
                Key::Home => 0,
                Key::End => last,
                Key::Delete if mods == Default::default() => return close.as_ref().map(|f| f(on)),
                _ => return None,
            };
            if mods.alt {
                return moved.as_ref().filter(|_| to != on).map(|f| f(on, to));
            }
            (mods == Default::default() && to != on).then(|| press(to))
        });
        match active {
            Some(key) => bar.active(key),
            None => bar,
        }
    }
}
