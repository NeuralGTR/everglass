use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use accesskit::Role;
use kurbo::{Point, Rect, Size, Vec2};
use parley::PositionedLayoutItem;
use peniko::Color;
use taffy::prelude::{AvailableSpace, FromFr, FromLength, NodeId, TaffyGridLine, TaffyTree};

use crate::canvas::{Canvas, GlyphRun, PaintMode};
use crate::edit::{DOT, Edit, Outcome};
use crate::el::{El, Kind, Source, Span};
use crate::input::{Input, Key, Mods, WheelUnit};
use crate::motion::Offset;
use crate::text::{Ask, Ink, TextEngine, TextLayout};
use crate::theme::Theme;

/// An app: its state, the messages that change it and what it looks like.
pub trait App: Sized + 'static {
    type Msg: Clone + Send + 'static;

    fn update(&mut self, msg: Self::Msg, cx: &mut Cx<Self::Msg>);
    fn view(&self, env: &Env) -> El<Self::Msg>;

    /// Runs once, before the first view.
    fn start(&mut self, _cx: &mut Cx<Self::Msg>) {}
    /// Keyboard shortcuts: keys that nothing on screen took.
    fn key(&self, _key: &Key, _mods: Mods) -> Option<Self::Msg> {
        None
    }
}

/// How much room there is, for views that arrange themselves differently on a phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SizeClass {
    /// A phone, or a window as narrow as one (under 600).
    Compact,
    /// A tablet, or a small window (under 1024).
    Medium,
    Wide,
}

/// Everything about the outside that a view may depend on. Set it, and the app is in that situation.
#[derive(Clone, Debug, PartialEq)]
pub struct Env {
    /// In logical pixels.
    pub size: Size,
    /// Physical pixels in a logical one.
    pub scale: f64,
    pub theme: Theme,
    /// The user's text size, 1 being normal.
    pub text_scale: f32,
    /// Fingers rather than a mouse.
    pub touch: bool,
    pub right_to_left: bool,
    pub reduced_motion: bool,
    /// Stands longer, accented text in for the app's own, to find what breaks when it is translated.
    pub pseudo: bool,
}

impl Default for Env {
    fn default() -> Self {
        Self {
            size: Size::new(1100.0, 720.0),
            scale: 1.0,
            theme: Theme::light(),
            text_scale: 1.0,
            touch: false,
            right_to_left: false,
            reduced_motion: false,
            pseudo: false,
        }
    }
}

impl Env {
    pub fn class(&self) -> SizeClass {
        match self.size.width {
            w if w < 600.0 => SizeClass::Compact,
            w if w < 1024.0 => SizeClass::Medium,
            _ => SizeClass::Wide,
        }
    }
}

/// Where text gets its letters from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fonts {
    /// The computer's own fonts.
    System,
    /// Only the ones built in, so pictures are the same on every machine. Latin, Greek and Cyrillic.
    Bundled,
}

/// Something the app asked the outside to do.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Effect {
    Copy(String),
    Paste,
    Open(String),
    Quit,
}

type Waker = Arc<Mutex<Option<Box<dyn Fn() + Send>>>>;

/// Sends messages to the app from another thread.
pub struct Proxy<M> {
    tx: Sender<M>,
    waker: Waker,
}

impl<M> Clone for Proxy<M> {
    fn clone(&self) -> Self {
        Self { tx: self.tx.clone(), waker: self.waker.clone() }
    }
}

impl<M> Proxy<M> {
    /// False when the app is gone.
    pub fn send(&self, m: M) -> bool {
        let sent = self.tx.send(m).is_ok();
        if let Some(wake) = self.waker.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            wake();
        }
        sent
    }
}

/// What an update can ask for besides changing the state.
pub struct Cx<M> {
    now: f64,
    proxy: Proxy<M>,
    tasks: Arc<AtomicUsize>,
    timers: Vec<(f64, M)>,
    effects: Vec<Effect>,
    focus: Option<String>,
}

impl<M: Send + 'static> Cx<M> {
    /// Seconds on the app's clock. In a window it follows real time; in a test or an agent's hands, theirs.
    pub fn now(&self) -> f64 {
        self.now
    }
    /// Sends a message later, on the app's clock.
    pub fn after(&mut self, seconds: f64, m: M) {
        self.timers.push((self.now + seconds, m));
    }
    pub fn proxy(&self) -> Proxy<M> {
        self.proxy.clone()
    }
    /// Does slow work on another thread, and sends what it returns.
    pub fn spawn(&mut self, work: impl FnOnce() -> M + Send + 'static) {
        /// Counts the task as over even when it panics.
        struct Done(Arc<AtomicUsize>);
        impl Drop for Done {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        let proxy = self.proxy.clone();
        self.tasks.fetch_add(1, Ordering::SeqCst);
        let done = Done(self.tasks.clone());
        std::thread::spawn(move || {
            proxy.send(work());
            drop(done);
        });
    }
    pub fn copy(&mut self, text: impl Into<String>) {
        self.effects.push(Effect::Copy(text.into()));
    }
    /// Opens a web address in the user's browser.
    pub fn open(&mut self, url: impl Into<String>) {
        self.effects.push(Effect::Open(url.into()));
    }
    pub fn quit(&mut self) {
        self.effects.push(Effect::Quit);
    }
    /// Moves the keyboard to the element with this key.
    pub fn focus(&mut self, key: impl Into<String>) {
        self.focus = Some(key.into());
    }
}

pub(crate) struct Node<M> {
    pub id: u64,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub el: El<M>,
    pub color: Color,
    pub secret: bool,
    pub disabled: bool,
    /// Where it is in the window, once springs have settled.
    pub rect: Rect,
    /// The part of the window it can show in.
    pub clip: Rect,
    /// Its place in its parent, before scrolling.
    local: Point,
    /// How tall its content is, for boxes that scroll.
    pub content: f64,
    pub shown: Option<Rc<TextLayout>>,
    /// The first row built, for lists.
    first: usize,
    /// What an input method is writing in it.
    composing: Option<(std::ops::Range<usize>, String)>,
    layout: NodeId,
}

#[derive(Default)]
struct State {
    scroll: f64,
    /// The user scrolled away from the end.
    unstuck: bool,
    /// How tall its box was, to know which rows of a list to build.
    height: Option<f64>,
    edit: Edit,
    motion: Option<Motion>,
    seen: bool,
}

struct Motion {
    local: Point,
    fill: [f32; 4],
    x: Offset,
    y: Offset,
    opacity: Offset,
    colors: [Offset; 4],
}

impl Motion {
    fn parts(&mut self) -> impl Iterator<Item = (&mut Offset, f64)> {
        let Motion { x, y, opacity, colors, .. } = self;
        [(x, 0.05), (y, 0.05), (opacity, 0.002)].into_iter().chain(colors.iter_mut().map(|c| (c, 0.002)))
    }
}

/// An element as tools see it.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeInfo {
    /// The same for as long as the element is on screen, whatever happens around it.
    pub id: u64,
    pub parent: Option<u64>,
    pub key: Option<String>,
    pub role: Role,
    pub name: String,
    /// The text of a field. `[secret]` when it is one.
    pub value: Option<String>,
    pub rect: Rect,
    /// The part that can be seen; empty when it is scrolled away.
    pub visible: Rect,
    pub source: Source,
    pub pressable: bool,
    pub focused: bool,
    pub disabled: bool,
    pub checked: Option<bool>,
    /// How far it is scrolled, and how far it can be.
    pub scroll: Option<(f64, f64)>,
}

impl NodeInfo {
    /// The short name tools use for it, like `@k3f9ab`.
    pub fn reference(&self) -> String {
        reference(self.id)
    }
}

pub(crate) fn reference(id: u64) -> String {
    let mut n = id % 36u64.pow(6);
    let mut s = String::from("@");
    for _ in 0..6 {
        s.push(char::from_digit((n % 36) as u32, 36).unwrap_or('0'));
        n /= 36;
    }
    s
}

/// A running app, seen from outside: what a window, a test and an agent have in common.
pub trait Drive {
    fn env(&self) -> &Env;
    fn set_env(&mut self, env: Env);
    fn handle(&mut self, input: Input);
    /// Moves the clock to `now` seconds: springs move and timers go off.
    fn tick(&mut self, now: f64);
    fn now(&self) -> f64;
    /// Takes messages from other threads. True when there were any.
    fn poll(&mut self) -> bool;
    /// Work started with [`Cx::spawn`] that isn't back yet.
    fn tasks(&self) -> usize;
    /// When the next timer goes off.
    fn next_timer(&self) -> Option<f64>;
    /// True while something moves, so the next frame differs from this one.
    fn animating(&mut self) -> bool;
    /// True once after anything on screen may have changed.
    fn take_redraw(&mut self) -> bool;
    fn paint(&mut self, canvas: &mut dyn Canvas, mode: PaintMode);
    fn nodes(&mut self) -> Vec<NodeInfo>;
    fn audit(&mut self) -> Vec<crate::Finding>;
    fn access_tree(&mut self) -> accesskit::TreeUpdate;
    fn access(&mut self, request: accesskit::ActionRequest);
    fn focus(&mut self, id: u64);
    /// What a press here would reach: the element in front and everything it is in.
    fn under(&mut self, at: Point) -> Vec<u64>;
    /// Scrolls whatever it is in until it can be seen.
    fn reveal(&mut self, id: u64);
    /// Where the caret is, for an input method's window.
    fn caret(&mut self) -> Option<Rect>;
    fn set_waker(&mut self, wake: Box<dyn Fn() + Send>);
    fn take_copied(&mut self) -> Option<String>;
    fn take_paste_request(&mut self) -> bool;
    fn take_opened(&mut self) -> Vec<String>;
    fn quitting(&self) -> bool;
}

pub struct Runtime<A: App> {
    pub app: A,
    pub(crate) env: Env,
    pub(crate) nodes: Vec<Node<A::Msg>>,
    states: HashMap<u64, State>,
    text: TextEngine,
    tree: TaffyTree<usize>,
    dirty: bool,
    redraw: bool,
    /// Go straight to the new places: the window changed, not the app.
    jump: bool,
    now: f64,
    pub(crate) focused: Option<u64>,
    /// The keyboard moved the focus, so show where it is.
    focus_shown: bool,
    hover: Option<u64>,
    pressed: Option<u64>,
    pointer: Option<Point>,
    timers: Vec<(f64, A::Msg)>,
    effects: Vec<Effect>,
    want_focus: Option<String>,
    /// The menus and dialogs that are open, and where the keyboard was before each.
    fronts: Vec<(u64, Option<u64>)>,
    proxy: Proxy<A::Msg>,
    rx: Receiver<A::Msg>,
    tasks: Arc<AtomicUsize>,
}

struct Inherit {
    color: Color,
    secret: bool,
    disabled: bool,
}

impl<A: App> Runtime<A> {
    pub fn new(app: A, env: Env, fonts: Fonts) -> Self {
        let (tx, rx) = channel();
        let mut rt = Self {
            app,
            env,
            nodes: Vec::new(),
            states: HashMap::new(),
            text: TextEngine::new(fonts),
            tree: TaffyTree::new(),
            dirty: true,
            redraw: true,
            jump: true,
            now: 0.0,
            focused: None,
            focus_shown: false,
            hover: None,
            pressed: None,
            pointer: None,
            timers: Vec::new(),
            effects: Vec::new(),
            want_focus: None,
            fronts: Vec::new(),
            proxy: Proxy { tx, waker: Arc::default() },
            rx,
            tasks: Arc::default(),
        };
        let mut cx = rt.cx();
        rt.app.start(&mut cx);
        rt.take(cx);
        rt
    }

    fn cx(&self) -> Cx<A::Msg> {
        Cx { now: self.now, proxy: self.proxy.clone(), tasks: self.tasks.clone(), timers: Vec::new(), effects: Vec::new(), focus: None }
    }

    fn take(&mut self, cx: Cx<A::Msg>) {
        self.timers.extend(cx.timers);
        self.effects.extend(cx.effects);
        self.want_focus = cx.focus.or(self.want_focus.take());
        self.dirty = true;
        self.redraw = true;
    }

    /// Gives the app a message, as an element would.
    pub fn send(&mut self, msg: A::Msg) {
        let mut cx = self.cx();
        self.app.update(msg, &mut cx);
        self.take(cx);
    }

    /// Builds and lays out the view again when something changed.
    pub(crate) fn refresh(&mut self) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        self.redraw = true;
        self.text.next_frame();
        let root = self.app.view(&self.env);
        self.nodes.clear();
        self.tree.clear();
        for s in self.states.values_mut() {
            s.seen = false;
        }
        let top = Inherit { color: self.env.theme.text, secret: false, disabled: false };
        let root = self.build(root, None, 0, &top, false);
        self.states.retain(|_, s| s.seen);
        self.measure(root);
        self.place(root, Point::ZERO, Rect::from_origin_size(Point::ZERO, self.env.size));
        self.lay_text();
        self.follow_focus();
        self.retarget();
        self.jump = false;
        if let Some(p) = self.pointer {
            self.hover = self.hit(p).map(|i| self.nodes[i].id);
        }
    }

    fn build(&mut self, mut el: El<A::Msg>, parent: Option<usize>, nth: usize, from: &Inherit, in_stack: bool) -> usize {
        let mut h = DefaultHasher::new();
        parent.map(|p| self.nodes[p].id).hash(&mut h);
        match &el.key {
            Some(k) => k.hash(&mut h),
            None => (nth, std::mem::discriminant(&el.kind)).hash(&mut h),
        }
        let id = h.finish();
        let children = std::mem::take(&mut el.children);
        let composing = self.states.get(&id).and_then(|s| s.edit.composing.clone());
        let is_new = !self.states.contains_key(&id);
        let state = self.states.entry(id).or_default();
        state.seen = true;
        if is_new && el.autofocus {
            self.focused = Some(id);
        }
        let here = Inherit {
            color: el.look.color.unwrap_or(from.color),
            secret: from.secret || el.secret,
            disabled: from.disabled || el.disabled,
        };
        if self.env.pseudo
            && let Kind::Text(spans) = &mut el.kind
        {
            pseudo(spans);
        }
        if self.env.right_to_left {
            el.style.direction = taffy::Direction::Rtl;
        }
        if in_stack {
            el.style.grid_row = taffy::Line::from_line_index(1);
            el.style.grid_column = taffy::Line::from_line_index(1);
        }
        let stack = el.style.display == taffy::Display::Grid;
        if stack {
            el.style.grid_template_columns = vec![taffy::GridTemplateComponent::from_fr(1.0)];
            el.style.grid_template_rows = vec![taffy::GridTemplateComponent::from_fr(1.0)];
        }
        if parent.is_none() {
            el.style.size = taffy::Size::from_lengths(self.env.size.width as f32, self.env.size.height as f32);
        }
        // Only the rows in sight, and a few around them.
        let mut first = 0;
        let mut content = 0.0;
        let rows: Vec<El<A::Msg>> = match &el.kind {
            Kind::List { count, row_height, row } => {
                let each = f64::from(*row_height).max(1.0);
                content = each * *count as f64;
                let tall = state.height.unwrap_or(self.env.size.height);
                let scroll = if el.stick_to_end && !state.unstuck { (content - tall).max(0.0) } else { state.scroll };
                let scroll = scroll.min((content - tall).max(0.0));
                first = ((scroll / each) as usize).saturating_sub(3).min(*count);
                let last = (((scroll + tall) / each).ceil() as usize + 3).min(*count);
                (first..last)
                    .map(|i| {
                        let mut r = row(i);
                        r.key.get_or_insert_with(|| i.to_string());
                        r.h(*row_height).fixed()
                    })
                    .collect()
            }
            _ => Vec::new(),
        };
        let index = self.nodes.len();
        self.nodes.push(Node {
            id,
            parent,
            children: Vec::new(),
            el,
            color: here.color,
            secret: here.secret,
            disabled: here.disabled,
            rect: Rect::ZERO,
            clip: Rect::ZERO,
            local: Point::ZERO,
            content,
            shown: None,
            first,
            composing,
            layout: NodeId::from(0u64),
        });
        let kids: Vec<usize> =
            children.into_iter().chain(rows).enumerate().map(|(i, c)| self.build(c, Some(index), i, &here, stack)).collect();
        let style = self.nodes[index].el.style.clone();
        let ids: Vec<NodeId> = kids.iter().map(|k| self.nodes[*k].layout).collect();
        let leaf = matches!(self.nodes[index].el.kind, Kind::Text(_) | Kind::Input { .. });
        // Taffy only fails for nodes that aren't in the tree, and these were just made in it.
        self.nodes[index].layout = if leaf {
            self.tree.new_leaf_with_context(style, index).expect("a new node")
        } else {
            self.tree.new_with_children(style, &ids).expect("nodes of this tree")
        };
        self.nodes[index].children = kids;
        index
    }

    fn measure(&mut self, root: usize) {
        let Self { nodes, text, tree, env, .. } = self;
        let room = taffy::Size {
            width: AvailableSpace::from_length(env.size.width as f32),
            height: AvailableSpace::from_length(env.size.height as f32),
        };
        tree.compute_layout_with_measure(nodes[root].layout, room, |inputs, _, node, style| {
            taffy::compute_leaf_layout(
                inputs,
                style,
                |_, _| 0.0,
                |known, room| {
                    let Some(node) = node.map(|i| &nodes[*i]) else { return taffy::Size::ZERO };
                    let ask = ask(node, env);
                    let one_line = node.el.look.truncate || matches!(node.el.kind, Kind::Input { multiline: false, .. });
                    let wrap = match (known.width, room.width) {
                        _ if one_line => None,
                        (Some(w), _) => Some(w),
                        (None, AvailableSpace::Definite(w)) => Some(w),
                        (None, AvailableSpace::MinContent) => Some(0.0),
                        (None, AvailableSpace::MaxContent) => None,
                    };
                    let layout = if wrap == Some(0.0) {
                        // As narrow as its longest word.
                        let whole = text.layout(&ask, None);
                        let widest = whole.calculate_content_widths().min.ceil();
                        text.layout(&ask, Some(widest))
                    } else {
                        text.layout(&ask, wrap)
                    };
                    let field = matches!(node.el.kind, Kind::Input { .. });
                    taffy::Size {
                        width: known.width.unwrap_or(if field { 0.0 } else { layout.width().ceil() }),
                        height: known.height.unwrap_or(layout.height().ceil()),
                    }
                },
            )
        })
        .expect("the root of this tree");
    }

    fn place(&mut self, i: usize, origin: Point, clip: Rect) {
        let Ok(l) = self.tree.layout(self.nodes[i].layout).copied() else { return };
        let mut local = Point::new(f64::from(l.location.x), f64::from(l.location.y));
        if let Some(p) = self.nodes[i].parent
            && let Kind::List { row_height, .. } = self.nodes[p].el.kind
        {
            local.y += self.nodes[p].first as f64 * f64::from(row_height);
        }
        let size = Size::new(f64::from(l.size.width), f64::from(l.size.height));
        let rect = Rect::from_origin_size(origin + local.to_vec2(), size);
        let clip = if self.nodes[i].el.layer { Rect::from_origin_size(Point::ZERO, self.env.size) } else { clip };
        let children = self.nodes[i].children.clone();
        let mut inner = rect.origin();
        let mut inner_clip = clip;
        if self.nodes[i].el.scroll {
            let below = f64::from(l.padding.bottom + l.border.bottom);
            let list = matches!(self.nodes[i].el.kind, Kind::List { .. });
            if !list {
                let bottoms = children.iter().filter_map(|c| {
                    let c = &self.nodes[*c];
                    let l = self.tree.layout(c.layout).ok()?;
                    (!c.el.layer).then_some(f64::from(l.location.y + l.size.height))
                });
                self.nodes[i].content = bottoms.fold(0.0, f64::max) + below;
            }
            let most = (self.nodes[i].content - size.height).max(0.0);
            let stick = self.nodes[i].el.stick_to_end;
            if let Some(s) = self.states.get_mut(&self.nodes[i].id) {
                if s.height != Some(size.height) && list {
                    // The rows were chosen for another height: choose again with this one.
                    s.height = Some(size.height);
                    self.dirty = true;
                }
                s.scroll = if stick && !s.unstuck { most } else { s.scroll.clamp(0.0, most) };
                inner.y -= s.scroll;
            }
            inner_clip = clip.intersect(rect);
        }
        let n = &mut self.nodes[i];
        (n.rect, n.clip, n.local) = (rect, clip, local);
        for c in children {
            self.place(c, inner, inner_clip);
        }
    }

    /// Settles what every piece of text looks like at its final width.
    fn lay_text(&mut self) {
        for i in 0..self.nodes.len() {
            let Self { nodes, text, env, states, .. } = self;
            let node = &nodes[i];
            let width = inner(node).width() as f32;
            let shown = match &node.el.kind {
                Kind::Text(_) if node.el.look.truncate => text.truncated(&ask(node, env), width),
                Kind::Text(_) => text.layout(&ask(node, env), Some(width)),
                Kind::Input { value, multiline, .. } => {
                    let layout = text.layout(&ask(node, env), multiline.then_some(width));
                    if let Some(s) = states.get_mut(&node.id) {
                        s.edit.masked = node.el.secret;
                        s.edit.settle(value, &layout);
                    }
                    layout
                }
                _ => continue,
            };
            self.nodes[i].shown = Some(shown);
        }
        if self.dirty {
            // A list found out its height: once more, with the right rows.
            self.refresh();
        }
    }

    fn follow_focus(&mut self) {
        // A dialog takes the keyboard while it is open, and gives it back.
        while let Some((id, before)) = self.fronts.last().copied() {
            if self.index(id).is_some_and(|i| self.nodes[i].el.dismiss.is_some()) {
                break;
            }
            self.fronts.pop();
            self.focused = before;
        }
        if let Some(f) = self.front().filter(|f| self.fronts.iter().all(|(id, _)| *id != self.nodes[*f].id)) {
            let id = self.nodes[f].id;
            let inside = self.focused.and_then(|x| self.index(x)).is_some_and(|i| self.up(i, |n| n.id == id).is_some());
            self.fronts.push((id, self.focused.filter(|_| !inside)));
            if !inside {
                self.focused = None;
            }
        }
        if let Some(key) = self.want_focus.take()
            && let Some(n) = self.nodes.iter().find(|n| n.el.key.as_deref() == Some(&key))
        {
            self.focused = Some(n.id);
        }
        let gone = |id: u64, nodes: &[Node<A::Msg>]| !nodes.iter().any(|n| n.id == id && focusable(n));
        if self.focused.is_some_and(|id| gone(id, &self.nodes)) {
            self.focused = None;
        }
    }

    fn fill_of(&self, n: &Node<A::Msg>) -> Option<Color> {
        let l = &n.el.look;
        let pressed = self.pressed == Some(n.id) && self.hover_within(n.id);
        let hovered = !n.disabled && self.pressed.is_none_or(|p| p == n.id) && self.hover_within(n.id);
        match () {
            () if pressed && l.press_fill.is_some() => l.press_fill,
            () if hovered && l.hover_fill.is_some() => l.hover_fill,
            () => l.fill,
        }
    }

    fn hover_within(&self, id: u64) -> bool {
        let mut at = self.hover.and_then(|h| self.nodes.iter().position(|n| n.id == h));
        while let Some(i) = at {
            if self.nodes[i].id == id {
                return true;
            }
            at = self.nodes[i].parent;
        }
        false
    }

    /// Points springs at where things are now.
    fn retarget(&mut self) {
        let still = self.env.reduced_motion;
        for i in 0..self.nodes.len() {
            let n = &self.nodes[i];
            if n.el.motion.is_none() {
                continue;
            }
            let (local, enter) = (n.local, n.el.enter);
            // Fading to nothing keeps the colour, so it doesn't pass through black.
            let target = self.fill_of(n);
            let id = n.id;
            let Some(s) = self.states.get_mut(&id) else { continue };
            match &mut s.motion {
                None => {
                    let mut m = Motion {
                        local,
                        fill: target.unwrap_or(Color::TRANSPARENT).components,
                        x: Offset::default(),
                        y: Offset::default(),
                        opacity: Offset::default(),
                        colors: Default::default(),
                    };
                    if let Some(e) = enter.filter(|_| !still) {
                        m.x = Offset::at(e.from.x);
                        m.y = Offset::at(e.from.y);
                        m.opacity = Offset::at(e.opacity - 1.0);
                    }
                    s.motion = Some(m);
                }
                Some(m) => {
                    let to = match target {
                        Some(c) => {
                            if m.fill[3] + m.colors[3].x as f32 <= 0.0 {
                                m.fill = [c.components[0], c.components[1], c.components[2], m.fill[3]];
                            }
                            c.components
                        }
                        None => [m.fill[0], m.fill[1], m.fill[2], 0.0],
                    };
                    if !still && !self.jump {
                        m.x.x += m.local.x - local.x;
                        m.y.x += m.local.y - local.y;
                    }
                    if !still {
                        for (k, c) in m.colors.iter_mut().enumerate() {
                            c.x += f64::from(m.fill[k] - to[k]);
                        }
                    }
                    (m.local, m.fill) = (local, to);
                }
            }
        }
    }

    /// The order things are painted in, so the last one is in front.
    pub(crate) fn order(&self) -> Vec<usize> {
        let mut out = Vec::with_capacity(self.nodes.len());
        let mut layers = if self.nodes.is_empty() { Vec::new() } else { vec![0] };
        let mut at = 0;
        while at < layers.len() {
            let root = layers[at];
            at += 1;
            let mut stack = vec![root];
            while let Some(i) = stack.pop() {
                if i != root && self.nodes[i].el.layer {
                    continue;
                }
                out.push(i);
                stack.extend(self.nodes[i].children.iter().rev());
            }
            layers.extend(
                out.iter()
                    .rev()
                    .take_while(|i| **i != root)
                    .flat_map(|i| &self.nodes[*i].children)
                    .chain(&self.nodes[root].children)
                    .copied()
                    .filter(|c| self.nodes[*c].el.layer)
                    .collect::<std::collections::BTreeSet<_>>(),
            );
        }
        out
    }

    fn hit(&self, p: Point) -> Option<usize> {
        self.order().into_iter().rev().find(|i| {
            let n = &self.nodes[*i];
            let solid = n.el.look.fill.is_some() || !matches!(n.el.kind, Kind::Box) || n.el.press.is_some() || n.el.scroll;
            solid && n.rect.contains(p) && n.clip.contains(p)
        })
    }

    fn up(&self, from: usize, test: impl Fn(&Node<A::Msg>) -> bool) -> Option<usize> {
        let mut at = Some(from);
        while let Some(i) = at {
            if test(&self.nodes[i]) {
                return Some(i);
            }
            at = self.nodes[i].parent;
        }
        None
    }

    pub(crate) fn index(&self, id: u64) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }

    /// The menu or dialog in front, if there is one.
    pub(crate) fn front(&self) -> Option<usize> {
        self.order().into_iter().rev().find(|i| self.nodes[*i].el.dismiss.is_some())
    }

    /// What Tab goes through, in order: only what is in the dialog in front when there is one.
    pub(crate) fn focus_order(&self) -> Vec<usize> {
        let front = self.front();
        (0..self.nodes.len())
            .filter(|i| focusable(&self.nodes[*i]))
            .filter(|i| front.is_none_or(|f| self.up(*i, |n| n.id == self.nodes[f].id).is_some()))
            .collect()
    }

    pub(crate) fn scroll_of(&self, i: usize) -> Option<(f64, f64)> {
        let n = &self.nodes[i];
        let most = (n.content - n.rect.height()).max(0.0);
        n.el.scroll.then(|| (self.states.get(&n.id).map_or(0.0, |s| s.scroll), most))
    }

    fn scroll_to(&mut self, i: usize, y: f64) {
        let Some((was, most)) = self.scroll_of(i) else { return };
        let y = y.clamp(0.0, most);
        let id = self.nodes[i].id;
        if let Some(s) = self.states.get_mut(&id) {
            s.unstuck = y < most - 1.0;
            s.scroll = y;
        }
        if (y - was).abs() < 0.001 {
            return;
        }
        self.redraw = true;
        if self.nodes.iter().any(|n| matches!(n.el.kind, Kind::List { .. })) {
            self.dirty = true;
        } else {
            self.place(0, Point::ZERO, Rect::from_origin_size(Point::ZERO, self.env.size));
            self.retarget();
        }
    }

    fn press(&mut self, i: usize) {
        if let Some(m) = self.nodes[i].el.press.clone().filter(|_| !self.nodes[i].disabled) {
            self.send(m);
        }
    }

    fn field(&self) -> Option<usize> {
        let i = self.index(self.focused?)?;
        matches!(self.nodes[i].el.kind, Kind::Input { .. }).then_some(i)
    }

    fn change(&mut self, i: usize, value: String, caret: usize) {
        let id = self.nodes[i].id;
        if let Some(s) = self.states.get_mut(&id) {
            s.edit.pending = Some(caret..caret);
        }
        self.redraw = true;
        if let Some(f) = self.nodes[i].el.input.clone() {
            self.send(f(value));
        }
    }

    fn type_text(&mut self, new: &str, typed: bool) {
        let Some(i) = self.field() else { return };
        let Kind::Input { value, multiline, .. } = &self.nodes[i].el.kind else { return };
        let clean: String = new.chars().filter(|c| !c.is_control() || (*multiline && matches!(c, '\n' | '\t'))).collect();
        let (value, id) = (value.clone(), self.nodes[i].id);
        if clean.is_empty() || self.nodes[i].el.input.is_none() {
            return;
        }
        let Some(s) = self.states.get_mut(&id) else { return };
        let (value, caret) = s.edit.insert(&value, &clean, typed);
        self.change(i, value, caret);
    }

    fn key(&mut self, key: Key, mods: Mods) {
        if let Some(i) = self.field() {
            let node = &self.nodes[i];
            let Kind::Input { value, multiline, .. } = &node.el.kind else { return };
            let (value, multiline, id) = (value.clone(), *multiline, node.id);
            if key == Key::Enter {
                match node.el.submit.clone() {
                    Some(m) if !(multiline && mods.shift) => self.send(m),
                    _ if multiline => self.type_text("\n", false),
                    _ => {}
                }
                return;
            }
            if let (Some(layout), Some(s)) = (node.shown.clone(), self.states.get_mut(&id)) {
                match s.edit.key(&value, &layout, multiline, &key, mods) {
                    Outcome::Ignored => {}
                    Outcome::Moved => {
                        self.redraw = true;
                        return;
                    }
                    Outcome::Changed(v, caret) => return self.change(i, v, caret),
                    Outcome::Copy(t) => {
                        if !t.is_empty() {
                            self.effects.push(Effect::Copy(t));
                        }
                        return;
                    }
                    Outcome::Cut(t, v, caret) => {
                        self.effects.push(Effect::Copy(t));
                        return self.change(i, v, caret);
                    }
                    Outcome::WantsPaste => {
                        self.effects.push(Effect::Paste);
                        return;
                    }
                }
            }
        }
        let on = self.focused.and_then(|id| self.index(id));
        match key {
            Key::Tab if !mods.primary() && !mods.alt => {
                let order = self.focus_order();
                if order.is_empty() {
                    return;
                }
                let at = on.and_then(|i| order.iter().position(|o| *o == i));
                let next = match (at, mods.shift) {
                    (None, false) => 0,
                    (None, true) => order.len() - 1,
                    (Some(a), false) => (a + 1) % order.len(),
                    (Some(a), true) => (a + order.len() - 1) % order.len(),
                };
                let id = self.nodes[order[next]].id;
                Drive::focus(self, id);
                self.focus_shown = true;
                return;
            }
            Key::Escape => {
                if let Some(m) = self.front().and_then(|f| self.nodes[f].el.dismiss.clone()) {
                    return self.send(m);
                }
            }
            Key::Enter | Key::Char(' ') if on.is_some_and(|i| self.field().is_none() && self.nodes[i].el.press.is_some()) => {
                return self.press(on.unwrap_or_default());
            }
            _ => {}
        }
        if let Some(m) = self.app.key(&key, mods) {
            return self.send(m);
        }
        if self.field().is_none() {
            let by = |page: f64| match key {
                Key::Up => Some(-40.0),
                Key::Down => Some(40.0),
                Key::PageUp => Some(-page * 0.9),
                Key::PageDown => Some(page * 0.9),
                Key::Home => Some(f64::MIN),
                Key::End => Some(f64::MAX),
                _ => None,
            };
            let from = on.or_else(|| self.pointer.and_then(|p| self.hit(p)));
            let first = || self.nodes.iter().position(|n| n.el.scroll && n.content > n.rect.height());
            let target = from.and_then(|i| self.up(i, |n| n.el.scroll && n.content > n.rect.height())).or_else(first);
            if let Some(i) = target
                && let Some(by) = by(self.nodes[i].rect.height())
                && let Some((y, _)) = self.scroll_of(i)
            {
                self.scroll_to(i, y + by);
            }
        }
    }

    fn down(&mut self, at: Point, clicks: u8, shift: bool) {
        self.focus_shown = false;
        self.redraw = true;
        if let Some(f) = self.front()
            && !self.nodes[f].rect.contains(at)
            && let Some(m) = self.nodes[f].el.dismiss.clone()
        {
            return self.send(m);
        }
        let hit = self.hit(at);
        self.hover = hit.map(|i| self.nodes[i].id);
        let target = hit.and_then(|i| self.up(i, |n| focusable(n) || n.disabled && n.el.press.is_some()));
        let target = target.filter(|i| !self.nodes[*i].disabled);
        self.pressed = target.map(|i| self.nodes[i].id);
        self.focused = self.pressed;
        if let Some(i) = target
            && let Some(layout) = self.nodes[i].shown.clone()
            && matches!(self.nodes[i].el.kind, Kind::Input { .. })
        {
            let p = at - self.text_origin(i).to_vec2();
            let (x, y) = (p.x as f32, p.y as f32);
            if let Some(s) = self.states.get_mut(&self.nodes[i].id) {
                s.edit.selection = match clicks {
                    2 => parley::Selection::word_from_point(&layout, x, y),
                    3.. => parley::Selection::line_from_point(&layout, x, y),
                    _ if shift => s.edit.selection.shift_click_extension(&layout, x, y),
                    _ => parley::Selection::from_point(&layout, x, y),
                };
            }
        }
    }

    fn moved(&mut self, at: Point) {
        self.pointer = Some(at);
        let hover = self.hit(at).map(|i| self.nodes[i].id);
        if hover != self.hover {
            self.hover = hover;
            self.redraw = true;
            self.retarget();
        }
        // Dragging in a field selects.
        if let Some(i) = self.pressed.and_then(|id| self.index(id))
            && let (Kind::Input { .. }, Some(layout)) = (&self.nodes[i].el.kind, self.nodes[i].shown.clone())
        {
            let p = at - self.text_origin(i).to_vec2();
            if let Some(s) = self.states.get_mut(&self.nodes[i].id) {
                s.edit.selection = s.edit.selection.extend_to_point(&layout, p.x as f32, p.y as f32);
                self.redraw = true;
            }
        }
    }

    /// Where a node's text starts. A one-line field slides so that its caret can be seen.
    fn text_origin(&self, i: usize) -> Point {
        let n = &self.nodes[i];
        let r = inner(n);
        let mut o = r.origin();
        if let (Kind::Input { multiline: false, .. }, Some(l), Some(s)) = (&n.el.kind, &n.shown, self.states.get(&n.id))
            && self.focused == Some(n.id)
        {
            let x = s.edit.selection.focus().geometry(l, 1.0).x1;
            o.x -= (x - r.width() + 1.0).max(0.0);
        }
        o
    }

    fn paint_node(&self, i: usize, moved: Vec2, c: &mut dyn Canvas, mode: PaintMode, front: &mut Vec<(usize, Vec2)>) {
        let n = &self.nodes[i];
        let motion = self.states.get(&n.id).and_then(|s| s.motion.as_ref()).filter(|_| n.el.motion.is_some());
        let moved = moved + motion.map_or(Vec2::ZERO, |m| Vec2::new(m.x.x, m.y.x));
        let rect = n.rect + moved;
        let seen = (n.clip + moved).intersect(rect);
        let look = &n.el.look;
        // Children may stick out of a box, so it is only skipped when it cuts them off.
        if n.el.scroll && seen.area() <= 0.0 {
            return;
        }
        let opacity =
            look.opacity * motion.map_or(1.0, |m| (1.0 + m.opacity.x) as f32).clamp(0.0, 1.0) * if n.el.disabled { 0.5 } else { 1.0 };
        if opacity <= 0.0 {
            return;
        }
        if opacity < 1.0 {
            c.push_opacity(opacity);
        }
        if let Some((down, blur, color)) = look.shadow {
            c.shadow(rect + Vec2::new(0.0, down), look.radius, blur, color);
        }
        let fill = match motion {
            Some(m) => {
                let k = |i: usize| (m.fill[i] + m.colors[i].x as f32).clamp(0.0, 1.0);
                Some(Color::new([k(0), k(1), k(2), k(3)])).filter(|c| c.components[3] > 0.0)
            }
            None => self.fill_of(n),
        };
        if let Some(f) = fill {
            c.fill(rect, look.radius, f);
        }
        if let Some((w, color)) = look.border {
            c.stroke(rect, look.radius, f64::from(w), color);
        }
        let theme = &self.env.theme;
        if let Some(layout) = &n.shown {
            let origin = self.text_origin(i) + moved;
            let field = matches!(n.el.kind, Kind::Input { .. });
            if field {
                c.push_clip(inner(n) + moved, 0.0);
            }
            let focused = field && self.focused == Some(n.id);
            let edit = self.states.get(&n.id).map(|s| &s.edit);
            if n.secret && mode == PaintMode::Shared && !self.shows_placeholder(n) {
                c.fill(inner(n) + moved, 3.0, theme.muted);
            } else {
                if let Some(e) = edit.filter(|_| focused) {
                    for (b, _) in e.selection.geometry(layout) {
                        c.fill(Rect::new(b.x0, b.y0, b.x1, b.y1) + origin.to_vec2(), 2.0, theme.selection);
                    }
                }
                paint_text(layout, origin, c);
            }
            if let Some(e) = edit.filter(|_| focused) {
                let b = if self.shows_placeholder(n) {
                    parley::Cursor::from_byte_index(layout, 0, parley::Affinity::Downstream).geometry(layout, 1.5)
                } else {
                    e.selection.focus().geometry(layout, 1.5)
                };
                c.fill(Rect::new(b.x0, b.y0, b.x1, b.y1) + origin.to_vec2(), 0.0, theme.accent);
            }
            if field {
                c.pop_clip();
            }
        }
        if n.el.scroll {
            c.push_clip(rect, look.radius);
        }
        for k in &n.children {
            if self.nodes[*k].el.layer {
                front.push((*k, moved));
                continue;
            }
            // Rows and paragraphs out of sight cost nothing.
            let k_rect = self.nodes[*k].rect + moved;
            let near = rect.inflate(200.0, 200.0);
            if n.el.scroll && k_rect.intersect(near).area() <= 0.0 && k_rect.area() > 0.0 {
                continue;
            }
            self.paint_node(*k, moved, c, mode, front);
        }
        if let Some((y, most)) = self.scroll_of(i).filter(|(_, most)| *most > 0.0) {
            let tall = rect.height();
            let thumb = (tall * tall / n.content).max(28.0).min(tall);
            let top = rect.y0 + (tall - thumb) * (y / most);
            let bar = Rect::new(rect.x1 - 7.0, top + 2.0, rect.x1 - 3.0, top + thumb - 2.0);
            c.fill(bar, 2.0, theme.muted.with_alpha(0.45));
        }
        if n.el.scroll {
            c.pop_clip();
        }
        if self.focus_shown && self.focused == Some(n.id) {
            c.stroke(rect.inflate(2.0, 2.0), look.radius + 2.0, 2.0, theme.accent);
        }
        if opacity < 1.0 {
            c.pop_opacity();
        }
    }

    fn shows_placeholder(&self, n: &Node<A::Msg>) -> bool {
        matches!(&n.el.kind, Kind::Input { value, .. } if value.is_empty()) && n.composing.is_none()
    }
}

pub(crate) fn focusable<M>(n: &Node<M>) -> bool {
    !n.disabled && (n.el.press.is_some() || matches!(n.el.kind, Kind::Input { .. }))
}

/// The box its text is in: without padding and border.
pub(crate) fn inner<M>(n: &Node<M>) -> Rect {
    let side = |p: taffy::LengthPercentage, b: taffy::LengthPercentage| f64::from(p.into_raw().value()) + f64::from(b.into_raw().value());
    let (p, b) = (&n.el.style.padding, &n.el.style.border);
    let r = n.rect;
    Rect::new(
        r.x0 + side(p.left, b.left),
        r.y0 + side(p.top, b.top),
        (r.x1 - side(p.right, b.right)).max(r.x0 + side(p.left, b.left)),
        (r.y1 - side(p.bottom, b.bottom)).max(r.y0 + side(p.top, b.top)),
    )
}

fn ask<'a, M>(n: &'a Node<M>, env: &Env) -> Ask<'a> {
    let (spans, color) = match &n.el.kind {
        Kind::Input { value, .. } if let Some((r, new)) = &n.composing => {
            let spans = vec![Span::new(&value[..r.start]), Span::new(new).underline(), Span::new(&value[r.end..])];
            (Cow::Owned(spans), n.color)
        }
        Kind::Text(s) => (Cow::Borrowed(s.as_slice()), n.color),
        Kind::Input { value, placeholder, .. } if value.is_empty() => (Cow::Owned(vec![Span::new(placeholder)]), env.theme.muted),
        Kind::Input { value, .. } if n.el.secret => (Cow::Owned(vec![Span::new(DOT.repeat(value.chars().count()))]), n.color),
        Kind::Input { value, .. } => (Cow::Owned(vec![Span::new(value)]), n.color),
        _ => (Cow::Borrowed(&[][..]), n.color),
    };
    Ask { spans, look: &n.el.look, color, scale: env.text_scale }
}

fn paint_text(layout: &TextLayout, o: Point, c: &mut dyn Canvas) {
    let mut glyphs = Vec::new();
    for line in layout.lines() {
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(g) = item else { continue };
            let (run, style) = (g.run(), g.style());
            let Ink([r, gr, b, a]) = style.brush;
            let color = Color::from_rgba8(r, gr, b, a);
            glyphs.clear();
            glyphs.extend(g.positioned_glyphs().map(|p| (p.id, p.x + o.x as f32, p.y + o.y as f32)));
            let how = run.synthesis();
            let coords: Vec<i16> = run.normalized_coords().iter().map(|c| c.to_bits()).collect();
            c.glyphs(GlyphRun {
                font: run.font(),
                size: run.font_size(),
                coords: &coords,
                skew: how.skew(),
                embolden: how.embolden(),
                color,
                glyphs: &glyphs,
            });
            let m = run.font_metrics();
            let mut rule = |offset: f32, size: f32| {
                let x = o.x + f64::from(g.offset());
                let y = o.y + f64::from(g.baseline() - offset);
                c.fill(Rect::new(x, y, x + f64::from(g.advance()), y + f64::from(size.max(1.0))), 0.0, color);
            };
            if style.underline.is_some() {
                rule(m.underline_offset, m.underline_size);
            }
            if style.strikethrough.is_some() {
                rule(m.strikethrough_offset, m.strikethrough_size);
            }
        }
    }
}

/// About a third longer, with accents, in brackets: what a translation does to a screen.
fn pseudo(spans: &mut [Span]) {
    for s in spans.iter_mut().filter(|s| s.text.chars().any(char::is_alphabetic)) {
        let swapped = s.text.chars().map(|c| match c {
            'a' => 'å',
            'e' => 'é',
            'i' => 'î',
            'o' => 'ö',
            'u' => 'û',
            'A' => 'Å',
            'E' => 'É',
            'O' => 'Ö',
            c => c,
        });
        let more = s.text.chars().count().div_ceil(3);
        s.text = format!("[{}{}]", swapped.collect::<String>(), "~".repeat(more));
    }
}

impl<A: App> Drive for Runtime<A> {
    fn env(&self) -> &Env {
        &self.env
    }
    fn set_env(&mut self, env: Env) {
        if env != self.env {
            self.env = env;
            self.jump = true;
            self.dirty = true;
        }
    }

    fn handle(&mut self, input: Input) {
        self.refresh();
        match input {
            Input::Move(p) => self.moved(p),
            Input::Leave => {
                self.pointer = None;
                self.hover = None;
                self.redraw = true;
                self.retarget();
            }
            Input::Down { at, clicks, shift } => {
                self.pointer = Some(at);
                self.down(at, clicks, shift);
                self.refresh();
                self.retarget();
            }
            Input::Up(at) => {
                let pressed = self.pressed.take();
                self.hover = self.hit(at).map(|i| self.nodes[i].id);
                self.redraw = true;
                if let Some(i) = pressed.filter(|id| self.hover_within(*id)).and_then(|id| self.index(id)) {
                    self.press(i);
                }
                self.refresh();
                self.retarget();
            }
            Input::Wheel { at, by, unit } => {
                let by = if unit == WheelUnit::Lines { by * 40.0 } else { by };
                // The innermost box that can still go that way.
                let can = |i: usize| self.scroll_of(i).is_some_and(|(y, most)| if by.y < 0.0 { y > 0.0 } else { y < most });
                let mut to = self.hit(at);
                while let Some(i) = to.filter(|i| !can(*i)) {
                    to = self.nodes[i].parent;
                }
                if let Some((i, (y, _))) = to.and_then(|i| Some((i, self.scroll_of(i)?))) {
                    self.scroll_to(i, y + by.y);
                }
            }
            Input::Key { key, mods } => self.key(key, mods),
            Input::Text(t) => self.type_text(&t, true),
            Input::Paste(t) => self.type_text(&t.replace("\r\n", "\n"), false),
            Input::Preedit(t) => {
                if let Some(i) = self.field()
                    && let Kind::Input { value, .. } = &self.nodes[i].el.kind
                    && let Some(s) = self.states.get_mut(&self.nodes[i].id)
                {
                    s.edit.compose(value, t);
                    self.dirty = true;
                }
            }
        }
    }

    fn tick(&mut self, now: f64) {
        self.refresh();
        let dt = (now - self.now).max(0.0);
        self.now = self.now.max(now);
        for n in &self.nodes {
            let Some(spring) = n.el.motion else { continue };
            let Some(m) = self.states.get_mut(&n.id).and_then(|s| s.motion.as_mut()) else { continue };
            for (o, tolerance) in m.parts().filter(|(o, _)| **o != Offset::default()) {
                o.step(spring, dt);
                if o.settled(tolerance) {
                    *o = Offset::default();
                }
                self.redraw = true;
            }
        }
        while let Some(i) =
            (0..self.timers.len()).filter(|i| self.timers[*i].0 <= self.now).min_by(|a, b| self.timers[*a].0.total_cmp(&self.timers[*b].0))
        {
            let (_, m) = self.timers.remove(i);
            self.send(m);
        }
    }

    fn now(&self) -> f64 {
        self.now
    }

    fn poll(&mut self) -> bool {
        let mut any = false;
        while let Ok(m) = self.rx.try_recv() {
            self.send(m);
            any = true;
        }
        any
    }

    fn tasks(&self) -> usize {
        self.tasks.load(Ordering::SeqCst)
    }

    fn next_timer(&self) -> Option<f64> {
        self.timers.iter().map(|t| t.0).min_by(f64::total_cmp)
    }

    fn animating(&mut self) -> bool {
        self.refresh();
        self.states.values_mut().filter_map(|s| s.motion.as_mut()).any(|m| m.parts().any(|(o, _)| *o != Offset::default()))
    }

    fn take_redraw(&mut self) -> bool {
        self.refresh();
        std::mem::take(&mut self.redraw)
    }

    fn paint(&mut self, c: &mut dyn Canvas, mode: PaintMode) {
        self.refresh();
        c.fill(Rect::from_origin_size(Point::ZERO, self.env.size), 0.0, self.env.theme.background);
        let mut front = vec![(0, Vec2::ZERO)];
        let mut at = 0;
        while let Some((i, moved)) = front.get(at).copied() {
            self.paint_node(i, moved, c, mode, &mut front);
            at += 1;
        }
    }

    fn nodes(&mut self) -> Vec<NodeInfo> {
        self.refresh();
        (0..self.nodes.len()).map(|i| self.info(i)).collect()
    }

    fn audit(&mut self) -> Vec<crate::Finding> {
        self.refresh();
        self.find_problems()
    }

    fn access_tree(&mut self) -> accesskit::TreeUpdate {
        self.refresh();
        self.describe()
    }

    fn access(&mut self, r: accesskit::ActionRequest) {
        use accesskit::{Action, ActionData};
        self.refresh();
        let id = r.target_node.0;
        let Some(i) = self.index(id) else { return };
        match (r.action, r.data) {
            (Action::Click, _) => self.press(i),
            (Action::Focus, _) => Drive::focus(self, id),
            (Action::ScrollIntoView, _) => self.reveal(id),
            (Action::SetValue, Some(ActionData::Value(v))) if !self.nodes[i].disabled => {
                let end = v.len();
                self.change(i, v.into(), end);
            }
            // Dictation and other tools that write where the caret is.
            (Action::ReplaceSelectedText, Some(ActionData::Value(v))) if !self.nodes[i].disabled => {
                Drive::focus(self, id);
                self.handle(Input::Text(v.into()));
            }
            (Action::ScrollDown, _) => {
                let (y, page) = (self.scroll_of(i).map_or(0.0, |s| s.0), self.nodes[i].rect.height());
                self.scroll_to(i, y + page * 0.9);
            }
            (Action::ScrollUp, _) => {
                let (y, page) = (self.scroll_of(i).map_or(0.0, |s| s.0), self.nodes[i].rect.height());
                self.scroll_to(i, y - page * 0.9);
            }
            _ => {}
        }
    }

    fn focus(&mut self, id: u64) {
        self.refresh();
        if self.index(id).is_some_and(|i| focusable(&self.nodes[i])) {
            self.focused = Some(id);
            self.redraw = true;
            self.reveal(id);
        }
    }

    fn under(&mut self, at: Point) -> Vec<u64> {
        self.refresh();
        let mut out = Vec::new();
        let mut next = self.hit(at);
        while let Some(i) = next {
            out.push(self.nodes[i].id);
            next = self.nodes[i].parent;
        }
        out
    }

    fn reveal(&mut self, id: u64) {
        self.refresh();
        // From the inside out, as each box that scrolls moves the ones in it.
        let mut boxes = HashSet::new();
        while let Some(i) = self.index(id) {
            let mut at = self.nodes[i].parent;
            while let Some(p) = at {
                if self.nodes[p].el.scroll && !boxes.contains(&self.nodes[p].id) {
                    break;
                }
                at = self.nodes[p].parent;
            }
            let Some(p) = at else { return };
            boxes.insert(self.nodes[p].id);
            let (r, b) = (self.nodes[i].rect, self.nodes[p].rect);
            let y = self.scroll_of(p).map_or(0.0, |s| s.0);
            if r.y0 < b.y0 {
                self.scroll_to(p, y + r.y0 - b.y0 - 8.0);
            } else if r.y1 > b.y1 {
                self.scroll_to(p, y + (r.y1 - b.y1 + 8.0).min(r.y0 - b.y0));
            }
            self.refresh();
        }
    }

    fn caret(&mut self) -> Option<Rect> {
        self.refresh();
        let i = self.field()?;
        let n = &self.nodes[i];
        let b = self.states.get(&n.id)?.edit.selection.focus().geometry(n.shown.as_ref()?, 1.5);
        Some(Rect::new(b.x0, b.y0, b.x1, b.y1) + self.text_origin(i).to_vec2())
    }

    fn set_waker(&mut self, wake: Box<dyn Fn() + Send>) {
        *self.proxy.waker.lock().unwrap_or_else(|e| e.into_inner()) = Some(wake);
    }

    fn take_copied(&mut self) -> Option<String> {
        let i = self.effects.iter().rposition(|e| matches!(e, Effect::Copy(_)))?;
        let Effect::Copy(t) = self.effects.remove(i) else { return None };
        self.effects.retain(|e| !matches!(e, Effect::Copy(_)));
        Some(t)
    }

    fn take_paste_request(&mut self) -> bool {
        let before = self.effects.len();
        self.effects.retain(|e| *e != Effect::Paste);
        before != self.effects.len()
    }

    fn take_opened(&mut self) -> Vec<String> {
        let (open, rest) = std::mem::take(&mut self.effects).into_iter().partition(|e| matches!(e, Effect::Open(_)));
        self.effects = rest;
        open.into_iter().filter_map(|e: Effect| if let Effect::Open(u) = e { Some(u) } else { None }).collect()
    }

    fn quitting(&self) -> bool {
        self.effects.contains(&Effect::Quit)
    }
}
