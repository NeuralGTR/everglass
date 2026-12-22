use std::panic::Location;
use std::rc::Rc;

use accesskit::Role;
use kurbo::Vec2;
use peniko::Color;
use taffy::prelude::*;

use crate::motion::Spring;

/// The place in the app's code that made an element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source {
    pub file: &'static str,
    pub line: u32,
}

impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.file, self.line)
    }
}

/// A run of text with its own look, for [`rich`].
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
    pub underline: bool,
    pub strike: bool,
    pub color: Option<Color>,
}

impl Span {
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), bold: false, italic: false, mono: false, underline: false, strike: false, color: None }
    }
    pub fn bold(mut self) -> Self {
        self.bold = true;
        self
    }
    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }
    pub fn strike(mut self) -> Self {
        self.strike = true;
        self
    }
    pub fn color(mut self, c: Color) -> Self {
        self.color = Some(c);
        self
    }
}

pub enum Kind<M> {
    Box,
    Text(Vec<Span>),
    Input {
        value: String,
        placeholder: String,
        multiline: bool,
    },
    /// Rows made only while they can be seen.
    List {
        count: usize,
        row_height: f32,
        row: Rc<dyn Fn(usize) -> El<M>>,
    },
}

/// Where an element comes from the first time it appears.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Enter {
    pub opacity: f64,
    pub from: Vec2,
}

impl Enter {
    pub fn fade() -> Self {
        Self { opacity: 0.0, from: Vec2::ZERO }
    }
    /// Fades in while moving from this far away.
    pub fn from(x: f64, y: f64) -> Self {
        Self { opacity: 0.0, from: Vec2::new(x, y) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Justify {
    Start,
    Center,
    End,
    Between,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Look {
    pub fill: Option<Color>,
    pub hover_fill: Option<Color>,
    pub press_fill: Option<Color>,
    pub border: Option<(f32, Color)>,
    pub radius: f64,
    pub shadow: Option<(f64, f64, Color)>,
    pub opacity: f32,
    pub color: Option<Color>,
    pub size: f32,
    pub weight: f32,
    pub line_height: f32,
    pub mono: bool,
    pub center_text: bool,
    pub truncate: bool,
}

/// One element of a view: a box, some text, a text field or a list.
///
/// Every element remembers the line of code that made it, so a tool can lead from a pixel back to the source.
pub struct El<M> {
    pub(crate) kind: Kind<M>,
    pub(crate) source: Source,
    pub(crate) key: Option<String>,
    pub(crate) style: Style,
    pub(crate) look: Look,
    pub(crate) role: Option<Role>,
    pub(crate) label: Option<String>,
    pub(crate) press: Option<M>,
    pub(crate) input: Option<Rc<dyn Fn(String) -> M>>,
    pub(crate) submit: Option<M>,
    pub(crate) dismiss: Option<M>,
    pub(crate) disabled: bool,
    pub(crate) checked: Option<bool>,
    pub(crate) secret: bool,
    pub(crate) scroll: bool,
    pub(crate) stick_to_end: bool,
    pub(crate) layer: bool,
    pub(crate) autofocus: bool,
    pub(crate) motion: Option<Spring>,
    pub(crate) enter: Option<Enter>,
    pub(crate) allow: Vec<(crate::Rule, &'static str)>,
    pub(crate) children: Vec<El<M>>,
}

#[track_caller]
fn make<M>(kind: Kind<M>, direction: FlexDirection) -> El<M> {
    let at = Location::caller();
    El {
        kind,
        source: Source { file: at.file(), line: at.line() },
        key: None,
        style: Style { display: Display::Flex, flex_direction: direction, ..Default::default() },
        look: Look {
            fill: None,
            hover_fill: None,
            press_fill: None,
            border: None,
            radius: 0.0,
            shadow: None,
            opacity: 1.0,
            color: None,
            size: 14.0,
            weight: 400.0,
            line_height: 1.45,
            mono: false,
            center_text: false,
            truncate: false,
        },
        role: None,
        label: None,
        press: None,
        input: None,
        submit: None,
        dismiss: None,
        disabled: false,
        checked: None,
        secret: false,
        scroll: false,
        stick_to_end: false,
        layer: false,
        autofocus: false,
        motion: None,
        enter: None,
        allow: Vec::new(),
        children: Vec::new(),
    }
}

/// Children side by side.
#[track_caller]
pub fn row<M>() -> El<M> {
    make(Kind::Box, FlexDirection::Row).align(Align::Center)
}

/// Children one below the other.
#[track_caller]
pub fn col<M>() -> El<M> {
    make(Kind::Box, FlexDirection::Column)
}

/// Children on top of each other, the last one in front.
#[track_caller]
pub fn stack<M>() -> El<M> {
    let mut el = make(Kind::Box, FlexDirection::Row);
    el.style.display = Display::Grid;
    el
}

/// Takes the space that is left.
#[track_caller]
pub fn spacer<M>() -> El<M> {
    make(Kind::Box, FlexDirection::Row).grow()
}

#[track_caller]
pub fn text<M>(s: impl Into<String>) -> El<M> {
    make(Kind::Text(vec![Span::new(s)]), FlexDirection::Row)
}

/// Text whose parts look different.
#[track_caller]
pub fn rich<M>(spans: Vec<Span>) -> El<M> {
    make(Kind::Text(spans), FlexDirection::Row)
}

/// A text field showing `value`. The app owns the text: take the new one with [`El::on_input`].
#[track_caller]
pub fn input<M>(value: impl Into<String>) -> El<M> {
    make(Kind::Input { value: value.into(), placeholder: String::new(), multiline: false }, FlexDirection::Row)
}

/// `count` rows of one height, in a box that scrolls. Only the rows in sight are built, so it can hold a million.
#[track_caller]
pub fn list<M: 'static>(count: usize, row_height: f32, row: impl Fn(usize) -> El<M> + 'static) -> El<M> {
    make(Kind::List { count, row_height, row: Rc::new(row) }, FlexDirection::Column).scroll()
}

impl<M> El<M> {
    /// Names the element among its siblings, so it keeps its state, focus and motion when they change.
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }
    #[track_caller]
    pub fn child(mut self, el: El<M>) -> Self {
        // In a stack every child shares the one cell.
        self.children.push(el);
        self
    }
    pub fn children(mut self, els: impl IntoIterator<Item = El<M>>) -> Self {
        self.children.extend(els);
        self
    }
    /// Adds the child only when there is one.
    pub fn maybe(self, el: Option<El<M>>) -> Self {
        self.children(el)
    }
    /// Changes the element with `f` when `yes`.
    pub fn when(self, yes: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if yes { f(self) } else { self }
    }

    pub fn w(mut self, px: f32) -> Self {
        self.style.size.width = length(px);
        self
    }
    pub fn h(mut self, px: f32) -> Self {
        self.style.size.height = length(px);
        self
    }
    pub fn size(self, w: f32, h: f32) -> Self {
        self.w(w).h(h).fixed()
    }
    pub fn w_full(mut self) -> Self {
        self.style.size.width = percent(1.0_f32);
        self
    }
    pub fn h_full(mut self) -> Self {
        self.style.size.height = percent(1.0_f32);
        self
    }
    pub fn min_w(mut self, px: f32) -> Self {
        self.style.min_size.width = length(px);
        self
    }
    pub fn min_h(mut self, px: f32) -> Self {
        self.style.min_size.height = length(px);
        self
    }
    pub fn max_w(mut self, px: f32) -> Self {
        self.style.max_size.width = length(px);
        self
    }
    pub fn max_h(mut self, px: f32) -> Self {
        self.style.max_size.height = length(px);
        self
    }
    /// Takes the space that is left, and may be made smaller than its content.
    pub fn grow(mut self) -> Self {
        self.style.flex_grow = 1.0;
        self.style.flex_basis = length(0.0_f32);
        self.style.min_size = Size { width: length(0.0_f32), height: length(0.0_f32) };
        self
    }
    /// Never made smaller than it asks to be.
    pub fn fixed(mut self) -> Self {
        self.style.flex_shrink = 0.0;
        self
    }
    pub fn wrap(mut self) -> Self {
        self.style.flex_wrap = FlexWrap::Wrap;
        self
    }
    pub fn p(self, px: f32) -> Self {
        self.px(px).py(px)
    }
    pub fn px(mut self, px: f32) -> Self {
        self.style.padding.left = length(px);
        self.style.padding.right = length(px);
        self
    }
    pub fn py(mut self, px: f32) -> Self {
        self.style.padding.top = length(px);
        self.style.padding.bottom = length(px);
        self
    }
    pub fn gap(mut self, px: f32) -> Self {
        self.style.gap = Size { width: length(px), height: length(px) };
        self
    }
    /// Places children across the direction they run in.
    pub fn align(mut self, a: Align) -> Self {
        self.style.align_items = match a {
            Align::Start => AlignItems::START,
            Align::Center => AlignItems::CENTER,
            Align::End => AlignItems::END,
            Align::Stretch => AlignItems::STRETCH,
        };
        self
    }
    /// Places this element across its parent, whatever the parent says.
    pub fn align_self(mut self, a: Align) -> Self {
        self.style.align_self = Some(match a {
            Align::Start => AlignItems::START,
            Align::Center => AlignItems::CENTER,
            Align::End => AlignItems::END,
            Align::Stretch => AlignItems::STRETCH,
        });
        self
    }
    /// Places children along the direction they run in.
    pub fn justify(mut self, j: Justify) -> Self {
        self.style.justify_content = match j {
            Justify::Start => JustifyContent::START,
            Justify::Center => JustifyContent::CENTER,
            Justify::End => JustifyContent::END,
            Justify::Between => JustifyContent::SPACE_BETWEEN,
        };
        self
    }
    pub fn center(self) -> Self {
        self.align(Align::Center).justify(Justify::Center)
    }
    /// Taken out of the flow and placed at these distances from its parent's edges.
    pub fn absolute(mut self, top: Option<f32>, right: Option<f32>, bottom: Option<f32>, left: Option<f32>) -> Self {
        let side = |v: Option<f32>| v.map_or(auto(), length);
        self.style.position = Position::Absolute;
        self.style.inset = Rect { top: side(top), right: side(right), bottom: side(bottom), left: side(left) };
        self
    }

    pub fn fill(mut self, c: Color) -> Self {
        self.look.fill = Some(c);
        self
    }
    pub fn hover_fill(mut self, c: Color) -> Self {
        self.look.hover_fill = Some(c);
        self
    }
    pub fn press_fill(mut self, c: Color) -> Self {
        self.look.press_fill = Some(c);
        self
    }
    pub fn border(mut self, width: f32, c: Color) -> Self {
        self.look.border = Some((width, c));
        self.style.border = Rect::length(width);
        self
    }
    pub fn radius(mut self, r: f64) -> Self {
        self.look.radius = r;
        self
    }
    pub fn shadow(mut self, down: f64, blur: f64, c: Color) -> Self {
        self.look.shadow = Some((down, blur, c));
        self
    }
    pub fn opacity(mut self, o: f32) -> Self {
        self.look.opacity = o;
        self
    }
    /// The colour of its text.
    pub fn color(mut self, c: Color) -> Self {
        self.look.color = Some(c);
        self
    }
    pub fn font_size(mut self, px: f32) -> Self {
        self.look.size = px;
        self
    }
    pub fn weight(mut self, w: f32) -> Self {
        self.look.weight = w;
        self
    }
    pub fn bold(self) -> Self {
        self.weight(650.0)
    }
    pub fn mono(mut self) -> Self {
        self.look.mono = true;
        self
    }
    pub fn line_height(mut self, times: f32) -> Self {
        self.look.line_height = times;
        self
    }
    pub fn text_center(mut self) -> Self {
        self.look.center_text = true;
        self
    }
    /// One line, cut with an ellipsis when it doesn't fit.
    pub fn truncate(mut self) -> Self {
        self.look.truncate = true;
        self.style.min_size.width = length(0.0_f32);
        self
    }

    /// What it is to assistive technology and agents. Pressable elements are buttons unless this says otherwise.
    pub fn role(mut self, r: Role) -> Self {
        self.role = Some(r);
        self
    }
    /// Its name to assistive technology and agents, when its own text isn't one.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = Some(l.into());
        self
    }
    /// On or off, for a switch, a checkbox or a selected row.
    pub fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }
    pub fn disabled(mut self, yes: bool) -> Self {
        self.disabled = yes;
        self
    }
    /// Covers the content in pictures and trees made for agents, tests and bug reports. A field also hides what is
    /// typed on screen.
    pub fn secret(mut self) -> Self {
        self.secret = true;
        self
    }

    pub fn on_press(mut self, m: M) -> Self {
        self.press = Some(m);
        self
    }
    pub fn on_input(mut self, f: impl Fn(String) -> M + 'static) -> Self {
        self.input = Some(Rc::new(f));
        self
    }
    /// Enter in a field (with Shift it makes a new line in one that has lines).
    pub fn on_submit(mut self, m: M) -> Self {
        self.submit = Some(m);
        self
    }
    /// Escape, or a press outside it. For layers: menus and dialogs.
    pub fn on_dismiss(mut self, m: M) -> Self {
        self.dismiss = Some(m);
        self
    }
    pub fn placeholder(mut self, s: impl Into<String>) -> Self {
        if let Kind::Input { placeholder, .. } = &mut self.kind {
            *placeholder = s.into();
        }
        self
    }
    pub fn multiline(mut self) -> Self {
        if let Kind::Input { multiline, .. } = &mut self.kind {
            *multiline = true;
        }
        self
    }
    /// Focused when it first appears.
    pub fn autofocus(mut self) -> Self {
        self.autofocus = true;
        self
    }

    /// Scrolls up and down when its content is taller than it is.
    pub fn scroll(mut self) -> Self {
        self.scroll = true;
        self.style.overflow.y = taffy::Overflow::Scroll;
        self.style.min_size.height = length(0.0_f32);
        self
    }
    /// A scrolling box that stays at its end as content is added, until the user scrolls away: a chat, a log.
    pub fn stick_to_end(mut self) -> Self {
        self.stick_to_end = true;
        self
    }
    /// Drawn above everything else and not cut off by its parents: menus, dialogs, tooltips.
    pub fn layer(mut self) -> Self {
        self.layer = true;
        self
    }

    /// Moves to a new place or colour with a spring instead of jumping.
    pub fn motion(mut self, s: Spring) -> Self {
        self.motion = Some(s);
        self
    }
    /// How it first appears. Needs [`motion`](Self::motion).
    pub fn enter(mut self, e: Enter) -> Self {
        self.enter = Some(e);
        self
    }

    /// Tells [audits](crate::Finding) that breaking this rule here is on purpose, and why.
    pub fn allow(mut self, rule: crate::Rule, why: &'static str) -> Self {
        self.allow.push((rule, why));
        self
    }

    /// Turns the element's messages into another type, to use a part of the app inside another.
    pub fn map<N: 'static>(self, f: impl Fn(M) -> N + Clone + 'static) -> El<N>
    where
        M: 'static,
    {
        let kind = match self.kind {
            Kind::Box => Kind::Box,
            Kind::Text(s) => Kind::Text(s),
            Kind::Input { value, placeholder, multiline } => Kind::Input { value, placeholder, multiline },
            Kind::List { count, row_height, row } => {
                let f = f.clone();
                Kind::List { count, row_height, row: Rc::new(move |i| row(i).map(f.clone())) }
            }
        };
        let on_input = self.input.map(|g| {
            let f = f.clone();
            Rc::new(move |s| f(g(s))) as Rc<dyn Fn(String) -> N>
        });
        El {
            kind,
            source: self.source,
            key: self.key,
            style: self.style,
            look: self.look,
            role: self.role,
            label: self.label,
            press: self.press.map(&f),
            input: on_input,
            submit: self.submit.map(&f),
            dismiss: self.dismiss.map(&f),
            disabled: self.disabled,
            checked: self.checked,
            secret: self.secret,
            scroll: self.scroll,
            stick_to_end: self.stick_to_end,
            layer: self.layer,
            autofocus: self.autofocus,
            motion: self.motion,
            enter: self.enter,
            allow: self.allow,
            children: self.children.into_iter().map(|c| c.map(f.clone())).collect(),
        }
    }
}
