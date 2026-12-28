//! Ready-made controls. Each is an ordinary [`El`]: change any of it with the same methods as your own elements.
//!
//! They keep no state. A switch shows what the app says it shows, and sends a message when it is pressed.

use std::sync::OnceLock;

use accesskit::Role;
use kurbo::Size;
use peniko::Color;

use crate::app::Env;
use crate::el::{Act, Align, El, Enter, Icon, Justify, Phase, Pointer, Side, col, icon, row, spacer, stack, text};
use crate::input::Key;
use crate::menu::{Does, Item, Menu, WindowButtons};
use crate::motion::Spring;
use crate::theme::{Theme, over};

pub use crate::chart::{Plot, Series, chart, pie, series_color, short_number};
pub use crate::diff::{Changed, Diff};
pub use crate::fields::{Date, DateField, DateMsg, DateWords, color, combo, number, time};
#[cfg(feature = "markdown")]
pub use crate::markdown::markdown;
pub use crate::table::{Chosen, ChosenMsg, Column, Leaf, Table, tree};
pub use crate::tabs::Tabs;

/// How tall the menu bar is where the app draws it itself.
pub(crate) const BAR: f32 = 32.0;

/// The few icons the controls need. For others, make an [`Icon`] from SVG path data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    /// A tick.
    Check,
    /// An arrow down.
    Down,
    /// An arrow to the right.
    Next,
    /// A cross.
    Close,
    /// A plus.
    Plus,
    /// A minus.
    Minus,
    /// A magnifying glass.
    Search,
    /// Three dots.
    More,
    /// An arrow up.
    Up,
    /// An arrow to the left.
    Back,
    /// A page of a calendar.
    Calendar,
}

impl Glyph {
    /// The shape, for [`icon`] and [`icon_button`].
    pub fn icon(self) -> &'static Icon {
        static ALL: OnceLock<Vec<Icon>> = OnceLock::new();
        const PATHS: [&str; 11] = [
            "M5 12.5 L10 17.5 L19 7.5",
            "M6 9 L12 15 L18 9",
            "M9 6 L15 12 L9 18",
            "M6 6 L18 18 M18 6 L6 18",
            "M12 5 V19 M5 12 H19",
            "M5 12 H19",
            "M16 16 L20.5 20.5 M18 11 A7 7 0 1 1 4 11 A7 7 0 1 1 18 11",
            "M5 12 H5.01 M12 12 H12.01 M19 12 H19.01",
            "M6 15 L12 9 L18 15",
            "M15 6 L9 12 L15 18",
            "M6 6 H18 A2 2 0 0 1 20 8 V18 A2 2 0 0 1 18 20 H6 A2 2 0 0 1 4 18 V8 A2 2 0 0 1 6 6 M4 11 H20 M8 3.5 V8 M16 3.5 V8",
        ];
        let all = ALL.get_or_init(|| PATHS.iter().map(|p| Icon::lines(p, 24.0, 2.2).expect("a path of ours")).collect());
        &all[self as usize]
    }
}

fn tint(t: &Theme, amount: f32) -> Color {
    over(t.text.with_alpha(amount), t.raised)
}

pub(crate) fn quiet(t: &Theme) -> Color {
    t.text.with_alpha(0.08)
}

/// A button.
#[track_caller]
pub fn button<M>(t: &Theme, label: impl Into<String>, press: M) -> El<M> {
    row()
        .fixed()
        .center()
        .gap(8.0)
        .min_h(36.0)
        .px(14.0)
        .radius(9.0)
        .fill(t.raised)
        .hover_fill(tint(t, 0.06))
        .press_fill(tint(t, 0.12))
        .border(1.0, t.border)
        .target()
        .on_press(press)
        .child(text(label).weight(550.0).truncate())
}

/// The one button on a screen that matters most.
#[track_caller]
pub fn primary<M>(t: &Theme, label: impl Into<String>, press: M) -> El<M> {
    filled(t.accent, t.on_accent, label, press)
}

/// A button that deletes or can't be taken back.
#[track_caller]
pub fn danger<M>(t: &Theme, label: impl Into<String>, press: M) -> El<M> {
    filled(t.danger, if t.dark { Color::from_rgba8(40, 8, 6, 255) } else { Color::WHITE }, label, press)
}

#[track_caller]
fn filled<M>(fill: Color, ink: Color, label: impl Into<String>, press: M) -> El<M> {
    // Mixed away from the ink, so the label stays as easy to read.
    let away = if ink.components[0] > 0.5 { Color::BLACK } else { Color::WHITE };
    row()
        .fixed()
        .center()
        .gap(8.0)
        .min_h(36.0)
        .px(14.0)
        .radius(9.0)
        .fill(fill)
        .hover_fill(over(away.with_alpha(0.08), fill))
        .press_fill(over(away.with_alpha(0.16), fill))
        .color(ink)
        .target()
        .on_press(press)
        .child(text(label).weight(600.0).truncate())
}

/// A button that is only an icon. The name is its tooltip and what screen readers say.
#[track_caller]
pub fn icon_button<M>(t: &Theme, i: &Icon, name: impl Into<String>, press: M) -> El<M> {
    let name = name.into();
    row()
        .fixed()
        .center()
        .size(36.0, 36.0)
        .radius(9.0)
        .hover_fill(quiet(t))
        .press_fill(t.text.with_alpha(0.14))
        .target()
        .label(name.clone())
        .tooltip(name)
        .on_press(press)
        .child(icon(i, 18.0))
}

fn mark<M>(t: &Theme, on: bool, radius: f64, inside: El<M>) -> El<M> {
    let el = row().fixed().center().size(20.0, 20.0).radius(radius);
    if on { el.fill(t.accent).color(t.on_accent).child(inside) } else { el.fill(t.raised).border(1.5, t.muted) }
}

#[track_caller]
fn choice<M>(role: Role, on: bool, label: impl Into<String>, press: M, mark: El<M>) -> El<M> {
    let label = label.into();
    row()
        .target()
        .gap(10.0)
        .min_h(32.0)
        .radius(6.0)
        .role(role)
        .label(label.clone())
        .checked(on)
        .on_press(press)
        .child(mark)
        .child(text(label))
}

/// A box to tick, with its label.
#[track_caller]
pub fn checkbox<M>(t: &Theme, on: bool, label: impl Into<String>, press: M) -> El<M> {
    choice(Role::CheckBox, on, label, press, mark(t, on, 5.0, icon(Glyph::Check.icon(), 16.0)))
}

/// One of several choices, with its label.
#[track_caller]
pub fn radio<M>(t: &Theme, on: bool, label: impl Into<String>, press: M) -> El<M> {
    choice(Role::RadioButton, on, label, press, mark(t, on, 10.0, row().size(8.0, 8.0).radius(4.0).fill(t.on_accent)))
}

/// A switch, for something that takes effect at once.
#[track_caller]
pub fn switch<M>(t: &Theme, on: bool, label: impl Into<String>, press: M) -> El<M> {
    let knob = row().key("knob").size(18.0, 18.0).radius(9.0).fill(if on { t.on_accent } else { t.raised }).motion(Spring::snappy());
    let track = row()
        .key("track")
        .fixed()
        .size(40.0, 24.0)
        .px(3.0)
        .radius(12.0)
        .fill(if on { t.accent } else { t.muted })
        .motion(Spring::snappy())
        .justify(if on { Justify::End } else { Justify::Start })
        .child(knob);
    let label = label.into();
    row()
        .gap(12.0)
        .min_h(32.0)
        .radius(6.0)
        .target()
        .role(Role::Switch)
        .label(label.clone())
        .checked(on)
        .on_press(press)
        .child(text(label).grow())
        .child(track)
}

/// A number to drag, or to change with the arrow keys. It moves in steps of `step`.
#[track_caller]
pub fn slider<M: 'static>(
    t: &Theme,
    label: impl Into<String>,
    value: f64,
    range: (f64, f64),
    step: f64,
    set: impl Fn(f64) -> M + Clone + 'static,
) -> El<M> {
    let (min, max) = range;
    let wide = (max - min).max(f64::EPSILON);
    let snap = move |v: f64| (if step > 0.0 { min + ((v - min) / step).round() * step } else { v }).clamp(min, max);
    let part = ((value - min) / wide).clamp(0.0, 1.0) as f32;
    let share = |part: f32| row().share(part);
    let track = row()
        .w_full()
        .child(share(part).h(4.0).radius(2.0).fill(t.accent))
        .child(row().fixed().size(18.0, 18.0).radius(9.0).fill(t.accent).border(3.0, t.raised).shadow(
            1.0,
            4.0,
            Color::BLACK.with_alpha(0.3),
        ))
        .child(share(1.0 - part).h(4.0).radius(2.0).fill(over(t.text.with_alpha(0.18), t.background)));
    let by = if step > 0.0 { step } else { wide / 20.0 };
    let (drag, key, exact) = (set.clone(), set.clone(), set);
    row()
        .target()
        .role(Role::Slider)
        .label(label)
        .min_h(32.0)
        .min_w(80.0)
        .radius(6.0)
        .pointer(Pointer::Hand)
        .range(value, min, max)
        .on_set(move |v| exact(snap(v)))
        // The middle of the knob is where the pointer is.
        .on_drag(move |d| drag(snap(min + wide * d.part.x)))
        .on_key(move |k, _| {
            let to = match k {
                Key::Right | Key::Up => value + by,
                Key::Left | Key::Down => value - by,
                Key::Home => min,
                Key::End => max,
                _ => return None,
            };
            Some(key(snap(to)))
        })
        .child(track)
}

/// A part of a page under a title that opens and closes it. For an accordion, let the app keep which one is open.
#[track_caller]
pub fn section<M>(t: &Theme, title: impl Into<String>, open: bool, press: M, inside: El<M>) -> El<M> {
    let head = row()
        .key("title")
        .min_h(36.0)
        .target()
        .px(8.0)
        .gap(8.0)
        .radius(8.0)
        .hover_fill(quiet(t))
        .expanded(open)
        .on_press(press)
        .child(icon(if open { Glyph::Down } else { Glyph::Next }.icon(), 16.0).color(t.muted))
        .child(text(title).weight(600.0).grow());
    let inside = open.then(|| col().key("inside").align(Align::Stretch).p(8.0).enter(Enter::fade()).child(inside));
    col().align(Align::Stretch).child(head).maybe(inside)
}

/// How far something is, from 0 to 1.
#[track_caller]
pub fn progress<M>(t: &Theme, label: impl Into<String>, part: f64) -> El<M> {
    let part = part.clamp(0.0, 1.0);
    let mut done = row().h_full().radius(3.0).fill(t.accent);
    done.style.size.width = taffy::prelude::percent(part as f32);
    row()
        .w_full()
        .fixed()
        .h(6.0)
        .radius(3.0)
        .fill(over(t.text.with_alpha(0.14), t.background))
        .align(Align::Stretch)
        .role(Role::ProgressIndicator)
        .label(label)
        .range((part * 100.0).round(), 0.0, 100.0)
        .child(done)
}

/// Shows that something is going on.
#[track_caller]
pub fn spinner<M>(t: &Theme, label: impl Into<String>) -> El<M> {
    let dots = (0..3).map(|i| row().size(6.0, 6.0).radius(3.0).fill(t.muted).pulse(1.2, f64::from(i) * -0.2));
    row().fixed().gap(4.0).role(Role::ProgressIndicator).label(label).children(dots)
}

/// A small word next to something: a count, a state.
#[track_caller]
pub fn badge<M>(t: &Theme, words: impl Into<String>) -> El<M> {
    row()
        .fixed()
        .px(8.0)
        .py(2.0)
        .radius(9.0)
        .fill(over(t.text.with_alpha(0.1), t.background))
        .child(text(words).font_size(12.0).weight(550.0))
}

/// A raised box for things that belong together.
#[track_caller]
pub fn card<M>(t: &Theme) -> El<M> {
    col().align(Align::Stretch).gap(12.0).p(16.0).radius(14.0).fill(t.raised).border(1.0, t.border)
}

/// A thin line.
#[track_caller]
pub fn divider<M>(t: &Theme) -> El<M> {
    row().fixed().w_full().h(1.0).fill(t.border)
}

/// Tabs. `press` makes the message for the tab with a number. The keyboard goes to them as one, and the arrow keys
/// from one to the next. For tabs that close or change places there is [`Tabs`].
#[track_caller]
pub fn tabs<M: 'static>(env: &Env, names: &[&str], on: usize, press: impl Fn(usize) -> M + 'static) -> El<M> {
    let tabs = names.iter().enumerate().map(|(i, n)| (format!("tab-{i}"), (*n).to_owned()));
    let el = crate::tabs::Tabs::new(tabs, on, press).view(env);
    let t = &env.theme;
    el.gap(2.0).p(3.0).radius(10.0).fill(over(t.text.with_alpha(0.07), t.background))
}

/// The box of a menu, for [`El::popup`] and [`El::context_menu`].
#[track_caller]
pub fn menu<M>(t: &Theme) -> El<M> {
    let mut m = col()
        .align(Align::Stretch)
        .role(Role::Menu)
        // Not the colour of what it belongs to.
        .color(t.text)
        .p(5.0)
        .min_w(180.0)
        .radius(11.0)
        .fill(t.raised)
        .border(1.0, t.border)
        .shadow(8.0, 28.0, Color::BLACK.with_alpha(if t.dark { 0.5 } else { 0.18 }))
        .motion(Spring::snappy())
        .enter(Enter::scale(0.96))
        .exit(Enter::fade())
        .scroll();
    m.style.max_size.width = taffy::prelude::length(360.0_f32);
    m
}

/// A line of a [`menu`].
#[track_caller]
pub fn menu_item<M>(t: &Theme, label: impl Into<String>, press: M) -> El<M> {
    line(t, label).on_press(press)
}

/// A line of a [`menu`] that opens another one.
#[track_caller]
pub fn submenu<M: 'static>(t: &Theme, label: impl Into<String>, make: impl Fn() -> El<M> + 'static) -> El<M> {
    line(t, label).child(icon(Glyph::Next.icon(), 14.0).color(t.muted)).popup(Side::After, make)
}

#[track_caller]
pub(crate) fn line<M>(t: &Theme, label: impl Into<String>) -> El<M> {
    let label = label.into();
    row()
        .fixed()
        .gap(10.0)
        .min_h(32.0)
        .px(10.0)
        .radius(7.0)
        .target()
        .role(Role::MenuItem)
        .label(label.clone())
        .hover_fill(quiet(t))
        .child(text(label).truncate().grow())
}

/// One of a few, chosen from a menu.
#[track_caller]
pub fn select<M: Clone + 'static>(t: &Theme, label: impl Into<String>, choices: Vec<(String, M)>, on: usize) -> El<M> {
    let theme = *t;
    let label = label.into();
    let shown = choices.get(on).map_or(String::new(), |c| c.0.clone());
    row()
        .gap(8.0)
        .min_h(36.0)
        .px(12.0)
        .radius(9.0)
        .fill(t.raised)
        .hover_fill(tint(t, 0.06))
        .border(1.0, t.border)
        .target()
        .role(Role::ComboBox)
        .label(format!("{label}: {shown}"))
        .child(text(shown).truncate().grow())
        .child(icon(Glyph::Down.icon(), 16.0).color(t.muted))
        .popup(Side::Below, move || {
            let lines = choices.iter().enumerate().map(|(i, (name, m))| {
                let tick = if i == on { icon(Glyph::Check.icon(), 16.0) } else { row().fixed().size(16.0, 16.0) };
                menu_item(&theme, name.clone(), m.clone()).role(Role::ListBoxOption).checked(i == on).child(tick)
            });
            menu(&theme).role(Role::ListBox).label(label.clone()).children(lines)
        })
}

/// A dialog over everything else. Put it last in a [`stack`] that fills the window.
#[track_caller]
pub fn dialog<M>(t: &Theme, title: impl Into<String>, close: M, inside: El<M>) -> El<M> {
    let title = title.into();
    let mut card = card(t)
        .key("dialog")
        .role(Role::Dialog)
        .label(title.clone())
        .p(20.0)
        .gap(14.0)
        .shadow(16.0, 48.0, Color::BLACK.with_alpha(0.35))
        .on_dismiss(close)
        .motion(Spring::snappy())
        .enter(Enter::scale(0.96))
        .child(text(title).font_size(17.0).weight(650.0).heading(2))
        .child(inside);
    card.style.max_size.width = taffy::prelude::length(460.0_f32);
    card.style.flex_grow = 1.0;
    row()
        .key("dialog-behind")
        .layer()
        .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .p(20.0)
        .fill(Color::BLACK.with_alpha(0.4))
        .motion(Spring::snappy())
        .enter(Enter::fade())
        .exit(Enter::fade())
        .child(card)
}

/// A short message at the bottom of the window. Put it last in a [`stack`]; take it away with a timer.
#[track_caller]
pub fn toast<M>(t: &Theme, words: impl Into<String>) -> El<M> {
    let note = row()
        .px(16.0)
        .py(10.0)
        .radius(12.0)
        .fill(t.text)
        .color(t.background)
        .role(Role::Status)
        .live()
        .shadow(6.0, 20.0, Color::BLACK.with_alpha(0.3))
        .child(text(words));
    let mut el = row()
        .key("toast")
        .layer()
        .absolute(None, Some(16.0), Some(20.0), Some(16.0))
        .center()
        .motion(Spring::smooth())
        .enter(Enter::from(0.0, 24.0))
        .exit(Enter::from(0.0, 24.0))
        .child(note);
    el.passive = true;
    el
}

/// Keys as people write them on this system: `⇧⌘S` or `Ctrl+Shift+S`.
pub fn keys_shown(keys: &str) -> String {
    let mac = cfg!(any(target_os = "macos", target_os = "ios"));
    let mut keys: Vec<&str> = keys.split('+').collect();
    if mac {
        // The order that macOS has them in.
        let order = ["ctrl", "alt", "shift", "primary", "meta"];
        keys.sort_by_key(|k| order.iter().position(|o| o == k).unwrap_or(order.len()));
    }
    let parts: Vec<String> = keys
        .into_iter()
        .map(|k| match (k, mac) {
            ("primary", true) | ("meta", true) => "⌘".into(),
            ("shift", true) => "⇧".into(),
            ("alt", true) => "⌥".into(),
            ("ctrl", true) => "⌃".into(),
            ("primary", false) => "Ctrl".into(),
            (k, _) => {
                let mut c = k.chars();
                c.next().map_or(String::new(), |a| a.to_uppercase().chain(c).collect())
            }
        })
        .collect();
    parts.join(if mac { "" } else { "+" })
}

/// The app's menu bar, for systems that have none of their own.
pub(crate) fn menu_bar<M: Clone + 'static>(t: &Theme, menus: Vec<Menu<M>>) -> El<M> {
    let theme = *t;
    let each = menus.into_iter().map(move |m| {
        let title = m.title.clone();
        row()
            .key(title.clone())
            .px(10.0)
            .min_h(26.0)
            .radius(6.0)
            .role(Role::MenuItem)
            .label(title.clone())
            .hover_fill(quiet(&theme))
            .popup(Side::Below, move || menu_of(&theme, &m))
            .child(text(title).font_size(13.0))
    });
    row().key("menu-bar").role(Role::MenuBar).fixed().h(BAR).px(6.0).gap(2.0).fill(t.surface).children(each).child(spacer())
}

/// The buttons of a window whose title bar the system doesn't draw. They lie over everything, also over a dialog, and a press
/// on one leaves the keyboard where it is.
pub(crate) fn window_buttons<M: 'static>(env: &Env, words: &WindowButtons, grows: bool, room: Size) -> El<M> {
    static SIGNS: OnceLock<[Icon; 4]> = OnceLock::new();
    let [small, large, back, close] = SIGNS.get_or_init(|| {
        // One wide and half a point in, straight lines fill whole pixels. What is slanted looks thinner, and is wider for that.
        let paths = [
            ("M7 12.5 H17", 1.0),
            ("M7.5 7.5 H16.5 V16.5 H7.5 Z", 1.0),
            ("M7.5 9.5 H14.5 V16.5 H7.5 Z M9.5 9.5 V7.5 H16.5 V14.5 H14.5", 1.0),
            ("M7 7 L17 17 M17 7 L7 17", 1.3),
        ];
        paths.map(|(p, wide)| Icon::lines(p, 24.0, wide).expect("a path of ours"))
    });
    let t = &env.theme;
    let zoom = env.zoom as f32;
    let all = 2 + usize::from(grows);
    let one = (room.width / all as f64) as f32;
    let button = |key: &str, sign: &Icon, label: &str, what: Does| {
        let mut b = row().key(key).w(one).h(room.height as f32).fixed().center().role(Role::Button).label(label).focusable(false);
        b.act = Some(Act::Does(what));
        b.beside = true;
        b.color(t.text).child(icon(sign, 24.0 / zoom))
    };
    let middle = if env.maximized { (back, &words.restore) } else { (large, &words.maximize) };
    let red = Color::from_rgb8(196, 43, 28);
    row()
        .key("window-buttons")
        .layer()
        .absolute(Some(0.0), Some(0.0), None, Some(0.0))
        .justify(Justify::End)
        .child(button("window-minimize", small, &words.minimize, Does::Minimize).hover_fill(quiet(t)))
        .maybe(grows.then(|| button("window-maximize", middle.0, middle.1, Does::Zoom).hover_fill(quiet(t))))
        .child(button("window-close", close, &words.close, Does::CloseWindow).hover_fill(red).hover_color(Color::WHITE))
}

fn menu_of<M: Clone + 'static>(t: &Theme, m: &Menu<M>) -> El<M> {
    let theme = *t;
    menu(t).label(m.title.clone()).children(m.items.iter().map(move |i| match i {
        Item::Line => col().fixed().py(4.0).align(Align::Stretch).child(divider(&theme)),
        Item::More(m) => {
            let inner = m.clone();
            submenu(&theme, m.title.clone(), move || menu_of(&theme, &inner))
        }
        Item::Does { what, label } => {
            let mut el = line(&theme, label);
            el.act = Some(Act::Does(*what));
            el.maybe(what.keys().map(|k| text(keys_shown(k)).color(theme.muted).font_size(12.0)))
        }
        Item::Choice { label, keys, message, enabled, checked } => {
            let mut el = menu_item(&theme, label.clone(), message.clone()).disabled(!enabled);
            if *checked {
                el = el.checked(true).child(icon(Glyph::Check.icon(), 14.0));
            }
            el.maybe(keys.as_ref().map(|k| text(keys_shown(k)).color(theme.muted).font_size(12.0)))
        }
    }))
}

/// A handle between two parts of a window. `moved` gets how far it went, sideways.
#[track_caller]
pub fn splitter<M: 'static>(t: &Theme, label: impl Into<String>, moved: impl Fn(f64) -> M + 'static) -> El<M> {
    stack()
        .fixed()
        .w(7.0)
        .align(Align::Stretch)
        .role(Role::Splitter)
        .label(label)
        .pointer(Pointer::ResizeX)
        .on_drag(move |d| moved(if d.phase == Phase::Move { d.by.x } else { 0.0 }))
        .child(row().w(1.0).fill(t.border).align_self(Align::Center))
}

/// The edge of a panel that the user drags to make it wider or narrower, or moves with the arrow keys. `side` is where
/// the panel is from here: [`Side::Before`] for one at the start of the window. `set` gets the new width, within `range`.
#[track_caller]
pub fn panel_edge<M: 'static>(
    env: &Env,
    label: impl Into<String>,
    side: Side,
    width: f64,
    range: (f64, f64),
    set: impl Fn(f64) -> M + Clone + 'static,
) -> El<M> {
    // A finger needs more room than a pointer. It lies over what is on both sides, and takes no more room than the line.
    let wide: f64 = if env.touch { 44.0 } else { 7.0 };
    let over = -((wide - 7.0) / 2.0) as f32;
    let (least, most) = range;
    let t = &env.theme;
    // Where the pointer is and where the edge is, however far past its limits the pointer went.
    let sign = if side == Side::After { -1.0 } else { 1.0 };
    let (drag, key, exact) = (set.clone(), set.clone(), set);
    let more = if (side == Side::After) == env.right_to_left { Key::Right } else { Key::Left };
    stack()
        .fixed()
        .w(wide as f32)
        .margin(0.0, over, 0.0, over)
        .align(Align::Stretch)
        .role(Role::Splitter)
        .label(label)
        .pointer(Pointer::ResizeX)
        .range(width, least, most)
        .step(10.0)
        .on_set(move |w| exact(w.clamp(least, most)))
        .on_drag(move |d| {
            let by = if d.phase == Phase::Move { (d.part.x - 0.5) * wide * sign } else { 0.0 };
            drag((width + by).clamp(least, most).round())
        })
        .on_key(move |k, mods| {
            let by = if mods.shift { 1.0 } else { 10.0 };
            let to = match k {
                Key::Home => least,
                Key::End => most,
                Key::Left | Key::Right if *k == more => width + by,
                Key::Left | Key::Right => width - by,
                _ => return None,
            };
            Some(key(to.clamp(least, most)))
        })
        .child(row().w(1.0).fill(t.border).align_self(Align::Center))
}
