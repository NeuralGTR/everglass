use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet, FxHasher};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::channel;

use accesskit::Role;
use kurbo::{Affine, Point, Rect, RoundedRectRadii, Size, Vec2};
use peniko::Color;
use taffy::TraversePartialTree;
use taffy::prelude::{AvailableSpace, FromLength, NodeId, TaffyGridLine, TaffyTree, fr, length, minmax};

use crate::app::{App, Cx, Effect, Env, Fonts, Insert, Later, Notice, Proxy, Reveal, Running, Shared, Want};
use crate::carry::Carry;
use crate::code::Code;
use crate::draw::{Drawing, Op, Paint, PaintMode, Words};
use crate::edit::{DOT, Edit, Outcome};
use crate::el::{Drag, El, Enter, Fit, Kind, Phase, Pointer, Range, Side, Source, Span, Zoom};
use crate::film::Film;
use crate::input::{Input, Key, Mods, WheelUnit};
use crate::language::{choose_language, reads_right_to_left};
use crate::live::Button;
use crate::menu::{AppMenu, Chosen, Does, FileAsk, Menu, Numbered, Tray, Window};
use crate::motion::{Offset, Spring};
use crate::page::{self, Page, Place};
use crate::pen::Pen;
use crate::popup::{Open, Tip};
use crate::select::{Link, Selected};
use crate::spell::{SpellAsk, Spelling, marked};
use crate::text::{Ask, TextEngine, TextLayout};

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
    /// How wide its content is, for boxes that scroll sideways.
    pub wide: f64,
    /// Not all of its text is shown.
    pub short: bool,
    pub shown: Option<Rc<TextLayout>>,
    /// The text of a field.
    pub page: Option<Rc<Page>>,
    /// Which row of a list it is.
    pub row: Option<usize>,
    /// How tall the rows above it are that aren't built.
    skipped: f64,
    /// The element this is the open popup of.
    pub popup_of: Option<u64>,
    pub links: Vec<Link>,
    /// What an input method is writing in it.
    composing: Option<(std::ops::Range<usize>, String)>,
    /// The misspelled words of a field.
    pub wrong: Vec<std::ops::Range<usize>>,
    /// The number of how its text looks, for text and fields.
    words: u64,
    layout: NodeId,
    /// How many elements there are with those in it: they follow it.
    many: usize,
    /// Nothing in it depends on more than what it was made of, so it can be kept as it is.
    calm: bool,
    /// The width its text was laid out for.
    width: f32,
    /// It is in front, as in its element.
    layer: bool,
    /// Kept from the last build with all that is in it, and not moved since.
    whole: bool,
    /// It has something that few elements have.
    special: bool,
    kept: Option<u64>,
}

/// Something few elements need: it takes no room until it is changed.
pub(crate) struct Seldom<T>(Option<Box<T>>);

impl<T> Default for Seldom<T> {
    fn default() -> Self {
        Self(None)
    }
}

/// What a [`Seldom`] that was never changed shows.
pub(crate) trait Blank: Default + 'static {
    fn blank() -> &'static Self;
}

impl Blank for Edit {
    fn blank() -> &'static Self {
        static BLANK: std::sync::OnceLock<Edit> = std::sync::OnceLock::new();
        BLANK.get_or_init(Edit::default)
    }
}

impl Blank for Code {
    fn blank() -> &'static Self {
        static BLANK: std::sync::OnceLock<Code> = std::sync::OnceLock::new();
        BLANK.get_or_init(Code::default)
    }
}

impl<T: Blank> std::ops::Deref for Seldom<T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.0.as_deref().unwrap_or_else(|| T::blank())
    }
}

impl<T: Blank> std::ops::DerefMut for Seldom<T> {
    fn deref_mut(&mut self) -> &mut T {
        self.0.get_or_insert_default()
    }
}

#[derive(Default)]
pub(crate) struct State {
    pub scroll: f64,
    pub scroll_x: f64,
    pub(crate) moved: crate::bars::Moved,
    /// The user scrolled away from the end.
    unstuck: bool,
    /// How tall its box was, to know which rows of a list to build.
    height: Option<f64>,
    /// How tall each row turned out, for lists whose rows differ.
    rows: Vec<f32>,
    pub open: Option<Open>,
    /// Where the page of a web view is.
    pub web: Option<crate::WebAt>,
    pub hovered: bool,
    /// Where it was last told that the pointer is over it.
    pub pointed: Option<(Point, Size)>,
    /// How many letters it was last told fit in it.
    letters: Option<(usize, usize)>,
    pub edit: Seldom<Edit>,
    /// What is typed in a field that tells the app later, and what the app had there.
    draft: Option<(String, String)>,
    /// What it suggests was sent away.
    pub hushed: bool,
    /// How long its film has run.
    film: f64,
    /// Which of what it suggests the arrow keys are on.
    pub option: Option<usize>,
    /// Where it was last.
    pub place: Rect,
    /// How tall its popup may be.
    pub popup_room: Option<f64>,
    pub code: Seldom<Code>,
    /// What it last told the app is selected.
    told: Option<std::ops::Range<usize>>,
    /// The row it was last scrolled to, and the rows it last told are in sight.
    followed: Option<usize>,
    /// The part the arrow keys were on.
    active: Option<String>,
    rows_told: Option<std::ops::Range<usize>>,
    motion: Option<Box<Motion>>,
}

struct Motion {
    local: Point,
    fill: [f32; 4],
    x: Offset,
    y: Offset,
    opacity: Offset,
    scale: Offset,
    colors: [Offset; 4],
}

impl Motion {
    fn parts(&mut self) -> impl Iterator<Item = (&mut Offset, f64)> {
        let Motion { x, y, opacity, scale, colors, .. } = self;
        [(x, 0.05), (y, 0.05), (opacity, 0.002), (scale, 0.0005)].into_iter().chain(colors.iter_mut().map(|c| (c, 0.002)))
    }
}

/// What is left of an element that is on its way out.
struct Ghost {
    id: u64,
    screen: Drawing,
    shared: Drawing,
    middle: Point,
    to: Enter,
    spring: Spring,
    /// 1 when it starts to leave, 0 when it is gone.
    left: Offset,
}

/// An element as tools see it.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeInfo {
    /// The same for as long as the element is on screen, whatever happens around it.
    pub id: u64,
    /// The element it is in.
    pub parent: Option<u64>,
    /// The key the app gave it.
    pub key: Option<String>,
    /// What it is, for screen readers.
    pub role: Role,
    /// What it is called: its label, or the text in it.
    pub name: String,
    /// The text of a field. `[secret]` when it is one.
    pub value: Option<String>,
    /// Where it is in the window.
    pub rect: Rect,
    /// The part that can be seen; empty when it is scrolled away.
    pub visible: Rect,
    /// The line of code that made it.
    pub source: Source,
    /// Whether it can be pressed.
    pub pressable: bool,
    /// Whether the middle mouse button does something on it.
    pub middle: bool,
    /// Whether two presses close after each other do something of their own on it.
    pub double: bool,
    /// Something was typed that the app is told when Enter is pressed or the keyboard leaves.
    pub unfinished: bool,
    /// It isn't seen until the pointer or the keyboard comes near.
    pub waits: bool,
    /// What is typed goes into it while it is focused.
    pub takes_text: bool,
    /// It shows the picture of another program, and what is pressed and typed goes there.
    pub live: bool,
    /// It can be picked up and let go somewhere else.
    pub carries: bool,
    /// Things can be let go on it.
    pub takes: bool,
    /// It is picked up.
    pub carried: bool,
    /// Whether the keyboard is on it.
    pub focused: bool,
    /// Whether it can't be used now.
    pub disabled: bool,
    /// Whether it is ticked, on or chosen. None for what can't be.
    pub checked: Option<bool>,
    /// How far it is scrolled, and how far it can be.
    pub scroll: Option<(f64, f64)>,
    /// The number it shows, and its limits.
    pub range: Option<Range>,
    /// The order of the rows below it: true when the smallest comes first.
    pub sorted: Option<bool>,
    /// How deep it is in a tree, or the level of a heading.
    pub level: Option<usize>,
    /// What belongs to it is shown, or folded away.
    pub expanded: Option<bool>,
    /// The first and last line or row in sight and how many there are, for lists and [`code`](crate::code). They count from 1.
    pub lines: Option<(usize, usize, usize)>,
    /// Its tooltip.
    pub hint: Option<String>,
    /// The address a link leads to.
    pub link: Option<String>,
    /// The words of a field that are marked as misspelled.
    pub misspelled: Vec<String>,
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
    /// Everything about the screen that the app was told.
    fn env(&self) -> &Env;
    /// Changes the screen: its size, scale, colours or text size.
    fn set_env(&mut self, env: Env);
    /// Gives the app something the user did.
    fn handle(&mut self, input: Input);
    /// Moves the clock to `now` seconds: springs move and timers go off.
    fn tick(&mut self, now: f64);
    /// The app's clock, in seconds.
    fn now(&self) -> f64;
    /// Where the pointer is, when it is in the window.
    fn pointer_at(&self) -> Option<Point>;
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
    /// What the screen looks like. Equal to the last one when nothing has to be drawn.
    fn paint(&mut self, mode: PaintMode) -> Drawing;
    /// Everything on screen, from back to front.
    fn nodes(&mut self) -> Vec<NodeInfo>;
    /// What is wrong with the screen.
    fn audit(&mut self) -> Vec<crate::Finding>;
    /// The screen as screen readers get it.
    fn access_tree(&mut self) -> accesskit::TreeUpdate;
    /// Does what a screen reader asks.
    fn access(&mut self, request: accesskit::ActionRequest);
    /// Puts the keyboard on this element.
    fn focus(&mut self, id: u64);
    /// What a press here would reach: the element in front and everything it is in.
    fn under(&mut self, at: Point) -> Vec<u64>;
    /// Scrolls whatever it is in until it can be seen.
    fn reveal(&mut self, id: u64);
    /// Where text goes that is typed now, for an input method's window. None when it goes nowhere.
    fn caret(&mut self) -> Option<Rect>;
    /// Whether the keyboard is on the picture of another program, which wants to hear of every key, also of one that writes.
    fn takes_keys(&mut self) -> bool;
    /// Whether the picture of another program is in the window. That one goes by the time of the clock on the wall.
    fn shows_live(&mut self) -> bool;
    /// Called from other threads when there is something for [`poll`](Self::poll).
    fn set_waker(&mut self, wake: Box<dyn Fn() + Send>);
    /// Text the app or the user copied, once.
    fn take_copied(&mut self) -> Option<String>;
    /// A picture the app copied, once.
    fn take_copied_image(&mut self) -> Option<crate::Image>;
    /// Whether something should be pasted, once.
    fn take_paste_request(&mut self) -> bool;
    /// Whether files or a picture could be pasted where the keyboard is.
    fn takes_things(&mut self) -> bool;
    /// Links to open in the browser, once.
    fn take_opened(&mut self) -> Vec<String>;
    /// Whether the app wants to end.
    fn quitting(&self) -> bool;
    /// Whether the app asked, since the last time, for the window with this key to be shown in front (true) or hidden.
    fn take_shown(&mut self, window: &str) -> Option<bool>;
    /// What the menus asked of the window in front or of the app as a whole, once.
    fn take_does(&mut self) -> Vec<Does>;
    /// What the menus asked to read aloud, once. None ends what is being read.
    fn take_said(&mut self) -> Vec<Option<String>>;
    /// Words to show in the system's dictionary, once.
    fn take_looked_up(&mut self) -> Vec<String>;
    /// What the mouse pointer should look like.
    fn pointer(&mut self) -> Pointer;
    /// Notifications to show, once.
    fn take_notices(&mut self) -> Vec<Notice>;
    /// The user pressed the notification with this number.
    fn notice_pressed(&mut self, number: u64);
    /// Files the app waits for. Answer with [`answer_files`](Self::answer_files).
    fn asked_files(&self) -> Option<FileAsk>;
    /// Answers [`asked_files`](Self::asked_files); none cancels.
    fn answer_files(&mut self, files: Vec<PathBuf>);
    /// The menu bar, with a number for each choice. The first is [`app_menu`](Self::app_menu) when that has items.
    fn menus(&self) -> Vec<Menu<usize>>;
    /// The menu with the app's name, with the numbers its items have in [`menus`](Self::menus).
    fn app_menu(&self) -> AppMenu<usize>;
    /// Chooses the menu item with this number, in the window in front. Some items press a key: then this gives the key, to
    /// be handed to [`handle`](Self::handle).
    #[must_use]
    fn choose(&mut self, item: usize) -> Option<Input>;
    /// What the app's icon in the Dock says.
    fn badge(&self) -> Option<String>;
    /// The icon in the tray, with a number for each choice of its menu.
    fn tray(&self) -> Option<Tray<usize>>;
    /// Chooses the item of the tray's menu with this number.
    fn choose_tray(&mut self, item: usize);
    /// The keys that work while another app is in front.
    fn global_keys(&self) -> Vec<String>;
    /// The name under which only one copy of the app runs.
    fn one_copy(&self) -> Option<String>;
    /// Something in sight pulses or shimmers, which goes on for ever: worth a frame now and then, but nothing to wait for. Gives
    /// how many seconds may lie between two.
    fn pulsing(&mut self) -> Option<f64>;
    /// Sets the number of an element with a range, as assistive technology does.
    fn set_value(&mut self, id: u64, value: f64);
    /// Whether a finger that moves from here drags something, rather than scrolling.
    fn drags(&mut self, at: Point) -> bool;
    /// Scrolls a list until a row can be seen. False when it has no such row.
    fn reveal_row(&mut self, list: u64, row: usize) -> bool;
    /// Whether what is here can be picked up.
    fn carries(&mut self, at: Point) -> bool;
    /// What is picked up, and what it would be let go on.
    fn carrying(&self) -> Option<(u64, Option<u64>)>;
    /// Whether pressing here and moving drags the window.
    fn moves_window(&mut self, at: Point) -> bool;
    /// Whether something here has a menu of its own for the other mouse button.
    fn has_menu(&mut self, at: Point) -> bool;
    /// Whether the app draws behind the window's title bar.
    fn merged_title_bar(&self) -> bool;
    /// How tall the row with the system's buttons is on the screen, whatever the zoom, when the app says so.
    fn title_bar_height(&self) -> Option<f64>;
    /// What [`App::shows_desktop`] says.
    fn shows_desktop(&self) -> bool;
    /// Whether the app wants to run as one for X11 where there is Wayland.
    fn prefers_x11(&self) -> bool;
    /// The windows that should be open besides the first.
    fn windows(&self) -> Vec<Window>;
    /// The languages the app has words in.
    fn languages(&self) -> Vec<String>;
    /// What the first window is like.
    fn first_window(&self) -> Window;
    /// The user wants to close the first window. False when the app has something to ask first.
    fn ask_close(&mut self) -> bool;
    /// Whether a finger resting here selects text.
    fn selects(&mut self, at: Point) -> bool;
    /// Whether something here takes [`Input::Zoom`].
    fn zooms(&mut self, at: Point) -> bool;
    /// Another window of the same app.
    fn open_window(&self, key: &str, env: Env) -> Box<dyn Drive>;
    /// The user closed the window with this key.
    fn close_window(&mut self, key: &str);
    /// Whether someone answers [`take_spelling`](Self::take_spelling). Without that no word is marked.
    fn set_spelling(&mut self, on: bool);
    /// What to look up in a dictionary, once each. Give what was found to [`learn_spelling`](Self::learn_spelling).
    fn take_spelling(&mut self) -> Vec<SpellAsk>;
    /// The misspelled words of a text, or what may have been meant by a word.
    fn learn_spelling(&mut self, ask: SpellAsk, answer: Vec<String>);
    /// The web pages that should be on screen.
    fn web_views(&mut self) -> Vec<crate::WebView>;
    /// What web views were told to do, once each.
    fn take_web(&mut self) -> Vec<(u64, crate::WebDo)>;
    /// Something happened in a web view.
    fn web_told(&mut self, id: u64, event: crate::WebEvent);
    /// What the app wants of the microphone and the loudspeaker, once each.
    fn take_sounds(&mut self) -> Vec<crate::SoundDo>;
    /// What became of the piece or the listening with this number.
    fn sound_told(&mut self, id: u64, told: crate::SoundTold);
    /// Whether to wait for the pictures of a video, so that every moment looks the same each time. A window doesn't wait.
    fn be_patient(&mut self, yes: bool);
    /// What plays and listens now.
    fn sounds(&self) -> Vec<crate::SoundNow>;
    /// The questions where the user is that the system wasn't asked yet, once each.
    fn take_locates(&mut self) -> Vec<u64>;
    /// The answer to the question with this number.
    fn located(&mut self, id: u64, place: crate::Located);
    /// The questions that wait for an answer, with their keys.
    fn locating(&self) -> Vec<(u64, String)>;
    /// The user wants to quit. False when the app has something to ask first, or something else to do.
    fn ask_quit(&mut self) -> bool;
    /// Tells the app that this window is back after it hid it.
    fn came_back(&mut self);
    /// Tells the app where this window is.
    fn placed(&mut self, place: crate::Place);
    /// Shows what is under the pointer: its box, its name and the code that made it.
    fn set_inspect(&mut self, on: bool);
    /// Whether what is under the pointer is shown.
    fn inspecting(&self) -> bool;
}

/// The layout of an element, kept for as long as the element is there.
struct Kept {
    node: NodeId,
    leaf: bool,
    /// What its size comes from besides its style.
    content: u64,
    /// The last build that asked for it.
    turn: u64,
}

/// An app that runs: its state, its screen, and what the user is doing with it. It knows no window and no clock; whoever drives it tells it what happens.
pub struct Runtime<A: App> {
    pub(crate) shared: Rc<RefCell<Shared<A>>>,
    /// The version of the app this window shows.
    version: u64,
    pub(crate) env: Env,
    /// The same without the zoom.
    plain: Env,
    pub(crate) nodes: Vec<Node<A::Msg>>,
    ids: HashMap<u64, usize>,
    pub(crate) states: HashMap<u64, State>,
    ghosts: Vec<Ghost>,
    tree: TaffyTree<usize>,
    /// By id, and whether it is placed beside everything else.
    kept: HashMap<(u64, bool), Kept>,
    /// Those of elements whose id another one has too.
    twins: Vec<NodeId>,
    pub(crate) dirty: bool,
    pub(crate) redraw: bool,
    /// Go straight to the new places: the window changed, not the app.
    jump: bool,
    pub(crate) now: f64,
    pub(crate) focused: Option<u64>,
    /// The keyboard moved the focus, so show where it is.
    pub(crate) focus_shown: bool,
    pub(crate) hover: Option<u64>,
    pub(crate) pressed: Option<u64>,
    /// What was held when the pointer went down.
    down_mods: Mods,
    pub(crate) lives: crate::live::Lives,
    /// Who hears that the press was not in them, once it is let go.
    outside: Vec<u64>,
    /// What the middle button went down on.
    middle: Option<u64>,
    /// Where the pointer was when it last dragged.
    dragged: Option<Point>,
    pub(crate) carry: Option<Carry>,
    pub(crate) pointer: Option<Point>,
    pub(crate) tip: Option<Tip>,
    pub(crate) selected: Option<Selected>,
    /// The link that is being pressed.
    pub(crate) link_down: Option<u64>,
    inspect: bool,
    /// The field whose suggestions are shown.
    pub(crate) suggesting: Option<u64>,
    /// What had the keyboard before something new took it.
    unfocused: Option<u64>,
    pub(crate) want_focus: Option<String>,
    want_reveal: Vec<(String, Option<usize>, Reveal)>,
    /// What scrolls by itself to where the app wants it.
    pub(crate) glides: Vec<crate::reveal::Glide>,
    want_rows: Vec<(String, usize)>,
    want_insert: Vec<Insert>,
    want_select: Vec<(String, std::ops::Range<usize>)>,
    /// What keys do in the web view the keyboard is on.
    pub(crate) web_edits: Vec<(u64, crate::WebDo)>,
    /// What the menu of a text was opened on.
    pub(crate) menu_for: crate::popup::MenuFor,
    /// What the second of two presses went down on.
    double: Option<u64>,
    /// What is pasted next is only text.
    plain_paste: bool,
    /// What files are held over.
    over: Option<u64>,
    /// The menus and dialogs that are open, and where the keyboard was before each.
    fronts: Vec<(u64, Option<u64>)>,
    /// Popups and tooltips, laid out beside everything else.
    loose: Vec<NodeId>,
    /// The elements that move or show a film.
    pub(crate) moving: Vec<usize>,
    pub(crate) videos: Vec<crate::video::Playing>,
    /// A picture of a video is waited for.
    pub(crate) patient: bool,
    /// Whether a menu or a dialog is open.
    pub(crate) any_front: bool,
    /// The elements of the last build, while the next one is made.
    before: Vec<Option<Node<A::Msg>>>,
    /// Those with something that few elements have.
    pub(crate) special: Vec<usize>,
    /// What isn't there any more.
    gone: Vec<u64>,
    /// How many builds there were.
    turn: u64,
    /// What has its menu open. One that closed since the last build may still be here.
    pub(crate) opened: Vec<u64>,
    /// Those made by [`El::keep`].
    keeps: Vec<usize>,
    /// The surroundings changed, so nothing is as it was.
    changed: bool,
    /// The menu bar that waits is shown, and where the keyboard was before.
    bar_shown: bool,
    before_bar: Option<u64>,
    pub(crate) spelling: Spelling,
}

struct Inherit {
    color: Color,
    secret: bool,
    disabled: bool,
}

impl<A: App> Runtime<A> {
    /// Starts an app.
    pub fn new(app: A, env: Env, fonts: Fonts) -> Self {
        let (tx, rx) = channel();
        let mut text = TextEngine::new(fonts);
        for (what, data) in app.fonts() {
            text.add_font(what, data);
        }
        let shared = Shared {
            app,
            version: 0,
            timers: Vec::new(),
            running: Running::default(),
            effects: Vec::new(),
            wants: Vec::new(),
            asks: VecDeque::new(),
            sounds: Default::default(),
            locating: Default::default(),
            notices: VecDeque::new(),
            proxy: Proxy::new(tx),
            rx,
            tasks: Arc::default(),
            text,
        };
        let mut rt = Self::window(Rc::new(RefCell::new(shared)), env, 0.0);
        let mut cx = rt.cx();
        rt.shared.borrow_mut().app.start(&mut cx);
        rt.take(cx);
        rt
    }

    /// The language the app has chosen, or the nearest one it has, and how that is read.
    fn settle_language(app: &A, env: &mut Env) {
        let wanted = app.language().unwrap_or_else(|| env.language.clone());
        let language = choose_language(&[wanted], &app.languages());
        if language != env.language {
            env.right_to_left = reads_right_to_left(&language);
            env.language = language;
        }
    }

    /// How large the app shows everything. What isn't a size is as usual.
    fn zoom(app: &A) -> f64 {
        let zoom = app.zoom();
        if zoom.is_finite() { zoom.clamp(0.5, 3.0) } else { 1.0 }
    }

    /// How tall the row with the system's buttons is on the screen. What isn't a size is as usual.
    fn title_bar(app: &A) -> Option<f64> {
        let height = app.title_bar_height().filter(|h| h.is_finite() && app.merged_title_bar())?;
        Some((height * Self::zoom(app)).clamp(28.0, 100.0))
    }

    /// The same with everything as large as the app wants it, and the row with the system's buttons as tall.
    fn fitted(app: &A, plain: &Env) -> Env {
        let mut env = plain.clone();
        // Where the system has no buttons, or they are away, nothing is covered.
        if let Some(height) = Self::title_bar(app).filter(|_| env.title_room.height > 0.0) {
            // The system's buttons go in from the side as far as they go down (`Middle` in everglass-window).
            env.title_room.width += (height - env.title_room.height) / 2.0;
            env.title_room.height = height;
        }
        env.zoomed(Self::zoom(app))
    }

    /// Shows everything as large as the app wants it now. True when that is another size.
    fn settle_zoom(&mut self) -> bool {
        let new = Self::fitted(&self.shared.borrow().app, &self.plain);
        let (was, zoom) = (self.env.zoom, new.zoom);
        if was == zoom {
            // The row with the system's buttons may have another height by itself.
            return std::mem::replace(&mut self.env.title_room, new.title_room) != new.title_room;
        }
        (self.env.size, self.env.scale, self.env.zoom) = (new.size, new.scale, zoom);
        (self.env.title_room, self.env.title_end) = (new.title_room, new.title_end);
        // The pointer is where it was on the screen, over something else.
        self.pointer = self.pointer.map(|p| (p.to_vec2() * (was / zoom)).to_point());
        self.close_popups();
        self.jump = true;
        true
    }

    fn window(shared: Rc<RefCell<Shared<A>>>, env: Env, now: f64) -> Self {
        let plain = env.zoomed(1.0);
        let mut env = Self::fitted(&shared.borrow().app, &plain);
        Self::settle_language(&shared.borrow().app, &mut env);
        env.theme = shared.borrow().app.theme(env.dark);
        Self {
            shared,
            version: 0,
            env,
            plain,
            nodes: Vec::new(),
            ids: HashMap::default(),
            states: HashMap::default(),
            ghosts: Vec::new(),
            tree: TaffyTree::new(),
            kept: HashMap::default(),
            twins: Vec::new(),
            dirty: true,
            redraw: true,
            jump: true,
            now,
            focused: None,
            focus_shown: false,
            hover: None,
            pressed: None,
            down_mods: Mods::default(),
            lives: crate::live::Lives::default(),
            outside: Vec::new(),
            middle: None,
            dragged: None,
            carry: None,
            pointer: None,
            tip: None,
            selected: None,
            link_down: None,
            inspect: false,
            suggesting: None,
            unfocused: None,
            want_focus: None,
            want_reveal: Vec::new(),
            glides: Vec::new(),
            want_rows: Vec::new(),
            want_insert: Vec::new(),
            want_select: Vec::new(),
            web_edits: Vec::new(),
            menu_for: Default::default(),
            double: None,
            plain_paste: false,
            over: None,
            fronts: Vec::new(),
            loose: Vec::new(),
            moving: Vec::new(),
            videos: Vec::new(),
            patient: false,
            any_front: false,
            before: Vec::new(),
            special: Vec::new(),
            gone: Vec::new(),
            turn: 0,
            opened: Vec::new(),
            keeps: Vec::new(),
            changed: false,
            bar_shown: false,
            before_bar: None,
            spelling: Default::default(),
        }
    }

    /// Reads the app's state.
    pub fn with_app<T>(&self, f: impl FnOnce(&A) -> T) -> T {
        f(&self.shared.borrow().app)
    }

    fn cx(&self) -> Cx<A::Msg> {
        let s = self.shared.borrow();
        Cx {
            now: self.now,
            proxy: s.proxy.clone(),
            tasks: s.tasks.clone(),
            later: Vec::new(),
            effects: Vec::new(),
            asks: Vec::new(),
            wants: Vec::new(),
            window: Some(self.env.window.clone()),
            to: None,
        }
    }

    fn take(&mut self, cx: Cx<A::Msg>) {
        let mut s = self.shared.borrow_mut();
        s.version += 1;
        for l in cx.later {
            match l {
                Later::Timer(t) => s.timers.push(t),
                Later::Work(key, stop) => s.running.begin(key, stop),
                Later::Sound(ask) => s.sounds.ask(ask),
                Later::Locate(key, then) => s.locating.ask(key, then),
                Later::Notify(notice, pressed) => {
                    let number = s.notices.back().map_or(0, |n| n.0 + 1);
                    s.notices.push_back((number, pressed));
                    if s.notices.len() > 100 {
                        s.notices.pop_front();
                    }
                    s.effects.push(Effect::Notify(Notice { number: Some(number), ..notice }));
                }
                Later::Stop(key) => {
                    s.timers.retain(|t| t.key.as_deref() != Some(&key));
                    s.running.stop(&key);
                    s.sounds.stop(&key);
                    s.locating.stop(&key);
                }
                Later::StopAll(begin) => {
                    s.timers.retain(|t| !t.key.as_ref().is_some_and(|k| k.starts_with(&begin)));
                    s.running.stop_all(&begin);
                    s.sounds.stop_all(&begin);
                    s.locating.stop_all(&begin);
                }
            }
        }
        let hides = self.env.hides;
        s.effects.extend(cx.effects.into_iter().map(|e| match e {
            Effect::HideOrQuit if hides => Effect::Show(String::new(), false),
            Effect::HideOrQuit => Effect::Quit,
            e => e,
        }));
        s.asks.extend(cx.asks);
        let here = cx.window.unwrap_or_default();
        s.wants.extend(cx.wants.into_iter().map(|(to, what)| (to.unwrap_or_else(|| here.clone()), what)));
        // Nothing waits for a window that isn't there.
        let there: Vec<String> = s.app.windows().into_iter().map(|w| w.key).collect();
        let gone = |key: &str| !key.is_empty() && there.iter().all(|k| k != key);
        s.wants.retain(|(key, _)| !gone(key));
        s.effects.retain(|e| !matches!(e, Effect::Show(key, _) | Effect::Web(Some(key), ..) | Effect::Seek(Some(key), ..) if gone(key)));
        s.sounds.stop_windows(&there);
        drop(s);
        self.dirty = true;
        self.redraw = true;
    }

    pub(crate) fn effect(&self, e: Effect) {
        self.shared.borrow_mut().effects.push(e);
    }

    /// Gives the app a message, as an element would.
    pub fn send(&mut self, msg: A::Msg) {
        self.send_from(Some(self.env.window.clone()), msg);
    }

    /// Takes what the app wants of this window's screen.
    fn take_wants(&mut self) {
        let mut s = self.shared.borrow_mut();
        let (mine, others) = std::mem::take(&mut s.wants).into_iter().partition::<Vec<_>, _>(|(key, _)| *key == self.env.window);
        s.wants = others;
        drop(s);
        for (_, what) in mine {
            match what {
                Want::Focus(key) => self.want_focus = Some(key),
                Want::Reveal(key, how) => self.want_reveal.push((key, None, how)),
                Want::Row(key, row, how) if how == Reveal::default() => self.want_rows.push((key, row)),
                Want::Row(key, row, how) => self.want_reveal.push((key, Some(row), how)),
                Want::Insert(i) => self.want_insert.push(i),
                Want::Select(key, r) => self.want_select.push((key, r)),
            }
        }
    }

    /// The same for what happened in this window, or outside of them all.
    pub(crate) fn send_from(&mut self, window: Option<String>, msg: A::Msg) {
        let mut cx = self.cx();
        cx.window = window;
        self.shared.borrow_mut().app.update(msg, &mut cx);
        self.take(cx);
    }

    /// Builds and lays out the view again when something changed.
    pub(crate) fn refresh(&mut self) {
        // What the app is told about its layout may change it: a few times at most.
        for _ in 0..8 {
            self.leave_fields();
            let suggesting = self.suggester().map(|i| self.nodes[i].id);
            self.dirty |= std::mem::replace(&mut self.suggesting, suggesting) != suggesting;
            self.dirty |= self.follow_typing();
            let version = self.shared.borrow().version;
            if !self.dirty && version == self.version {
                self.tell_selected();
                self.tell_lives();
                if version == self.shared.borrow().version {
                    return;
                }
                continue;
            }
            if version != self.version {
                let was = (self.env.theme, self.env.language.clone());
                let shared = self.shared.borrow();
                Self::settle_language(&shared.app, &mut self.env);
                self.env.theme = shared.app.theme(self.env.dark);
                drop(shared);
                self.changed |= was != (self.env.theme, self.env.language.clone());
                self.changed |= self.settle_zoom();
            }
            self.take_wants();
            self.rebuild(version);
            self.insert_wanted();
            self.select_wanted();
            self.follow_carets();
            self.tell_letters();
            self.follow_rows();
            self.follow_active();
            self.tell_rows();
            self.tell_sizes();
        }
    }

    /// Writes what the app asked for at the caret of its fields.
    fn insert_wanted(&mut self) {
        while !self.want_insert.is_empty() {
            let (key, words) = self.want_insert.remove(0);
            let field = |n: &Node<A::Msg>| n.el.key.as_deref() == Some(&key) && !n.disabled;
            let Some(i) = self.nodes.iter().position(field) else { continue };
            if let Some(c) = self.code(i) {
                let r = c.range();
                let new = words(&c.text[..r.start], &c.text[r.end..]);
                return self.write_code(i, &new, false);
            }
            let Kind::Input { value, .. } = &self.nodes[i].el.kind else { continue };
            let Some(r) = self.states.get(&self.nodes[i].id).map(|s| s.edit.range(value)) else { continue };
            let new = words(&value[..r.start], &value[r.end..]);
            // The next one goes after it, once the app has taken this.
            return self.write(i, &new, false);
        }
    }

    /// Selects what the app asked for.
    fn select_wanted(&mut self) {
        for (key, r) in std::mem::take(&mut self.want_select) {
            let Some(i) = self.nodes.iter().position(|n| n.el.key.as_deref() == Some(&key)) else { continue };
            let Some(s) = self.states.get_mut(&self.nodes[i].id) else { continue };
            match &self.nodes[i].el.kind {
                Kind::Code { value, .. } => {
                    (s.code.anchor, s.code.caret) = (value.floor_char_boundary(r.start), value.floor_char_boundary(r.end));
                    s.code.follow = true;
                }
                Kind::Input { value, .. } => {
                    s.edit.pending = Some(r);
                    if let Some(page) = &self.nodes[i].page {
                        s.edit.settle(value, page);
                    }
                }
                _ => continue,
            }
            self.redraw = true;
        }
    }

    /// Tells the app what is selected in its fields, when that changed.
    fn tell_selected(&mut self) {
        let mut told = Vec::new();
        for n in self.special.iter().map(|i| &self.nodes[*i]) {
            let (Some(f), Some(s)) = (&n.el.on_select, self.states.get_mut(&n.id)) else { continue };
            let now = match &n.el.kind {
                Kind::Code { .. } => s.code.range(),
                Kind::Input { value, .. } => s.edit.range(value),
                _ => continue,
            };
            if s.told.as_ref() != Some(&now) {
                told.push(f(now.clone()));
                s.told = Some(now);
            }
        }
        told.into_iter().for_each(|m| self.send(m));
    }

    /// Goes to the rows the app asked for, and to those that lists follow.
    fn follow_rows(&mut self) {
        let mut to = Vec::new();
        for (i, n) in self.special.iter().map(|i| (*i, &self.nodes[*i])) {
            if let Some(s) = self.states.get_mut(&n.id)
                && s.followed != n.el.follow
            {
                s.followed = n.el.follow;
                to.extend(n.el.follow.map(|row| (i, row)));
            }
        }
        for (key, row) in std::mem::take(&mut self.want_rows) {
            to.extend(self.nodes.iter().position(|n| n.el.key.as_deref() == Some(&key)).map(|i| (i, row)));
        }
        for (i, row) in to {
            self.show_row(i, row);
        }
    }

    /// Keeps the part that the arrow keys are on in sight, for what scrolls sideways.
    fn follow_active(&mut self) {
        for i in self.special.clone() {
            let n = &self.nodes[i];
            let Some(s) = self.states.get_mut(&n.id).filter(|s| s.active != n.el.active) else { continue };
            s.active.clone_from(&n.el.active);
            let Some((x, _)) = self.scroll_x_of(i) else { continue };
            let Some(on) = self.active_in(i) else { continue };
            let (r, room) = (self.nodes[on].rect, inner(&self.nodes[i]));
            if r.x0 < room.x0 {
                self.scroll_x_to(i, x + r.x0 - room.x0);
            } else if r.x1 > room.x1 {
                self.scroll_x_to(i, x + r.x1 - room.x1);
            }
        }
    }

    /// The part of an element that its arrow keys are on.
    pub(crate) fn active_in(&self, i: usize) -> Option<usize> {
        let key = self.nodes[i].el.active.as_ref()?;
        (0..self.nodes.len())
            .find(|k| self.nodes[*k].el.key.as_ref() == Some(key) && *k != i && self.up(*k, |n| n.id == self.nodes[i].id).is_some())
    }

    /// Whether it is only seen when the pointer or the keyboard comes near, and isn't.
    pub(crate) fn away(&self, i: usize) -> bool {
        let n = &self.nodes[i];
        if !n.el.shy || self.env.touch {
            return false;
        }
        let Some(g) = self.group_of(n) else { return false };
        let within = |k: usize| self.up(k, |n| n.id == self.nodes[g].id).is_some();
        let keyboard = self.focus_shown && self.focused.and_then(|f| self.index(f)).is_some_and(within);
        // Asked for each such element, so it goes by the few that are open.
        let open = |id: &u64| self.states.get(id).is_some_and(|s| s.open.is_some()) && self.index(*id).is_some_and(within);
        !(self.hover_within(self.nodes[g].id) || keyboard || self.opened.iter().any(open))
    }

    /// What the parts that wait for the pointer go by.
    pub(crate) fn group_of(&self, n: &Node<A::Msg>) -> Option<usize> {
        n.parent.and_then(|p| self.up(p, |n| n.el.group)).or(n.parent)
    }

    /// Scrolls a list until a row is in sight.
    fn show_row(&mut self, i: usize, row: usize) {
        let (Some((y, _)), Some((top, tall, fitted))) = (self.scroll_of(i), self.row_at(i, row)) else { return };
        let room = inner(&self.nodes[i]).height();
        if top < y {
            self.scroll_to(i, top);
        } else if top + tall > y + room {
            // Rows of unknown height below it would push it away from the end, but not from the start.
            self.scroll_to(i, if fitted { top } else { top + tall - room });
        }
    }

    /// Where a row of a list starts, how tall it is, and whether rows are as tall as what is in them.
    pub(crate) fn row_at(&self, i: usize, row: usize) -> Option<(f64, f64, bool)> {
        let n = &self.nodes[i];
        let Kind::List { count, row_height, fitted, .. } = n.el.kind else { return None };
        let s = self.states.get(&n.id).filter(|_| row < count)?;
        let one = f64::from(row_height).max(1.0);
        let gap = if fitted { f64::from(n.el.style.gap.height.into_raw().value()) } else { 0.0 };
        let tall = |k: usize| if fitted { s.rows.get(k).filter(|h| **h >= 0.0).map_or(one, |h| f64::from(*h)) } else { one };
        let top = if fitted { (0..row).map(|k| tall(k) + gap).sum() } else { one * row as f64 };
        Some((top, tall(row), fitted))
    }

    /// The first and last row of a list that can be seen.
    pub(crate) fn rows_in_sight(&self, i: usize) -> Option<(usize, usize)> {
        let n = &self.nodes[i];
        let Kind::List { .. } = n.el.kind else { return None };
        let sight = n.rect.intersect(n.clip);
        let rows = n.children.iter().map(|c| &self.nodes[*c]);
        let mut seen = rows.filter(|r| r.rect.intersect(sight).height() > 0.5).filter_map(|r| r.row);
        let first = seen.next()?;
        Some((first, seen.next_back().unwrap_or(first)))
    }

    /// Tells the app which rows can be seen, when that changed.
    fn tell_rows(&mut self) {
        let mut told = Vec::new();
        for i in self.special.clone() {
            let Some(f) = &self.nodes[i].el.on_rows else { continue };
            let now = self.rows_in_sight(i).map_or(0..0, |(a, b)| a..b + 1);
            if let Some(s) = self.states.get_mut(&self.nodes[i].id)
                && s.rows_told.as_ref() != Some(&now)
            {
                s.rows_told = Some(now.clone());
                told.push(f(now));
            }
        }
        told.into_iter().for_each(|m| self.send(m));
    }

    /// Tells elements how many letters fit in them, when that changed.
    fn tell_letters(&mut self) {
        let mut told = Vec::new();
        for i in self.special.clone() {
            let n = &self.nodes[i];
            let Some(f) = &n.el.on_letters else { continue };
            let (wide, tall) = self.shared.borrow_mut().text.letter(&n.el.look, self.env.text_scale);
            let tall = if n.el.lines.is_some() { tall.round().max(1.0) } else { tall };
            let room = inner(n);
            // A letter that fits to a hair fits.
            let fits = |room: f64, one: f64| (room / one.max(1.0) + 0.001).floor().max(0.0) as usize;
            let now = (fits(room.width(), wide), fits(room.height(), tall));
            if let Some(s) = self.states.get_mut(&n.id)
                && s.letters != Some(now)
            {
                s.letters = Some(now);
                told.push(f(now.0, now.1));
            }
        }
        told.into_iter().for_each(|m| self.send(m));
    }

    fn rebuild(&mut self, version: u64) {
        self.version = version;
        self.redraw = true;
        self.shared.borrow_mut().text.next_frame();
        let states = &self.states;
        self.opened.retain(|id| states.get(id).is_some_and(|s| s.open.is_some()));
        let quiet = self.tip.is_none() && self.opened.is_empty();
        self.know(quiet);
        let root = self.root();
        self.lay_out(root);
        let before = std::mem::take(&mut self.before);
        // Lists find out how tall they and their rows are, and may need others: a few times at most.
        for _ in 0..6 {
            if !self.dirty {
                break;
            }
            self.know(quiet);
            let root = self.root();
            self.lay_out(root);
        }
        self.before.clear();
        self.dirty = false;
        self.haunt(before);
        for id in std::mem::take(&mut self.gone) {
            if self.index(id).is_none() {
                self.states.remove(&id);
                self.ids.remove(&id);
            }
        }
        self.find_links();
        self.follow_focus();
        self.retarget();
        self.jump = false;
        if let Some(p) = self.pointer {
            self.hover = self.hit(p).map(|i| self.nodes[i].id);
        }
        for (key, row, how) in std::mem::take(&mut self.want_reveal) {
            let Some(id) = self.nodes.iter().find(|n| n.el.key.as_deref() == Some(&key)).map(|n| n.id) else { continue };
            match row {
                Some(row) => self.reveal_row_as(id, row, how),
                None => self.reveal_node(id, how),
            }
        }
    }

    /// Says which elements [`El::keep`] may keep.
    fn know(&self, quiet: bool) {
        let numbers = self.keeps.iter().map(|i| (*i, &self.nodes[*i])).filter(|(_, n)| quiet && !self.changed && n.calm);
        let at = numbers.filter_map(|(i, n)| Some((n.kept?, (i, n.many)))).collect();
        let nested = self.keeps.windows(2).any(|w| w[1] < w[0] + self.nodes[w[0]].many);
        crate::el::KNOWN.set(crate::el::Known::new(at, nested));
    }

    /// What the app shows, with the window's buttons over it where the system draws none.
    fn root(&self) -> El<A::Msg> {
        let shared = self.shared.borrow();
        if !shared.app.merged_title_bar() {
            return self.below_menus(&shared.app);
        }
        // They are there or not, but the view stays in the same place among the elements.
        let view = self.below_menus(&shared.app).h(self.env.size.height as f32).w_full().fixed();
        let view = crate::el::col().w_full().h_full().align(crate::el::Align::Stretch).child(view);
        let mut room = self.env.title_end;
        if room == Size::ZERO {
            return view;
        }
        if self.has_bar(&shared.app) {
            room.height = f64::from(crate::ui::BAR);
        }
        let key = &self.env.window;
        let window =
            if key.is_empty() { Some(shared.app.first_window()) } else { shared.app.windows().into_iter().find(|w| w.key == *key) };
        let grows = window.is_none_or(|w| w.resizable);
        view.child(crate::ui::window_buttons(&self.env, &shared.app.window_buttons(&self.env), grows, room))
    }

    /// Whether the menu bar is drawn above the view now.
    fn has_bar(&self, app: &A) -> bool {
        let ours = self.env.menu_bar && self.env.window.is_empty();
        ours && (self.bar_shown || !app.menu_bar_waits()) && !all_menus(app, "").is_empty()
    }

    /// The view, below its menu bar when Everglass draws that.
    fn below_menus(&self, app: &A) -> El<A::Msg> {
        let ours = self.env.menu_bar && self.env.window.is_empty();
        let menus = if ours { all_menus(app, "") } else { Vec::new() };
        if menus.is_empty() {
            return app.view(&self.env);
        }
        let mut below = self.env.clone();
        // Away or not, the view stays in the same place among the elements, and so keeps what was typed and scrolled.
        let bar = if self.has_bar(app) {
            below.size.height = (below.size.height - f64::from(crate::ui::BAR)).max(1.0);
            // It is the title bar then.
            below.title_end = Size::ZERO;
            crate::ui::menu_bar(&self.env.theme, menus).when(app.merged_title_bar(), El::moves_window)
        } else {
            crate::el::row().fixed()
        };
        let view = app.view(&below).h(below.size.height as f32).w_full().fixed();
        crate::el::col().align(crate::el::Align::Stretch).child(bar).child(view)
    }

    fn lay_out(&mut self, root: El<A::Msg>) {
        self.dirty = false;
        self.turn += 1;
        self.before = std::mem::take(&mut self.nodes).into_iter().map(Some).collect();
        self.nodes.reserve(self.before.len());
        self.keeps.clear();
        for twin in std::mem::take(&mut self.twins) {
            self.tree.remove(twin).expect("a node of this tree");
        }
        let top = Inherit { color: self.env.theme.text, secret: false, disabled: false };
        self.loose.clear();
        self.moving.clear();
        self.special.clear();
        self.any_front = false;
        let root = self.build(root, None, 0, &top, false);
        crate::el::KNOWN.take();
        self.changed = false;
        let mut ids = self.inside(root);
        ids.append(&mut self.loose);
        self.set_inside(self.nodes[root].layout, &ids);
        let before = std::mem::take(&mut self.before);
        for n in before.iter().flatten() {
            let beside = n.el.anchor.is_some();
            let there = self.index(n.id);
            // A popup and what is beside it can have the same key, and so the same id: only one of the two may have gone.
            let key = (n.id, beside);
            if there.is_none_or(|i| self.nodes[i].el.anchor.is_some() != beside)
                && self.kept.get(&key).is_some_and(|k| k.turn != self.turn)
                && let Some(old) = self.kept.remove(&key)
            {
                self.tree.remove(old.node).expect("a node of this tree");
            }
            if there.is_none() {
                self.gone.push(n.id);
            }
        }
        self.before = before;
        self.measure(root);
        self.place(root, Point::ZERO, Rect::from_origin_size(Point::ZERO, self.env.size));
        self.lay_text();
    }

    /// Keeps a drawing of what left with an exit, so it can fade away.
    fn haunt(&mut self, before: Vec<Option<Node<A::Msg>>>) {
        let mut ghosts = std::mem::take(&mut self.ghosts);
        ghosts.retain(|g| self.index(g.id).is_none());
        self.ghosts = ghosts;
        if self.env.reduced_motion || self.jump {
            return;
        }
        let can = before.iter().flatten().filter(|n| n.el.exit.is_some() && n.el.motion.is_some());
        let left: HashSet<u64> = can.map(|n| n.id).filter(|id| self.index(*id).is_none()).collect();
        if left.is_empty() {
            return;
        }
        let leaves = |n: &Node<A::Msg>| left.contains(&n.id);
        // Those that were kept are gone from it: the others move together.
        let mut nth = 0..;
        let places: Vec<Option<usize>> = before.iter().map(|n| n.as_ref().and_then(|_| nth.next())).collect();
        let mut before: Vec<Node<A::Msg>> = before.into_iter().flatten().collect();
        for n in &mut before {
            n.parent = n.parent.and_then(|p| places[p]);
            n.children = n.children.iter().filter_map(|c| places[*c]).collect();
        }
        let now = std::mem::replace(&mut self.nodes, before);
        let mut out = Vec::new();
        for i in 0..self.nodes.len() {
            let n = &self.nodes[i];
            let mut above = n.parent;
            while above.is_some_and(|p| !leaves(&self.nodes[p])) {
                above = above.and_then(|p| self.nodes[p].parent);
            }
            // What is in something that leaves goes with it.
            let (Some(to), Some(spring), None) = (n.el.exit.filter(|_| leaves(n)), n.el.motion, above) else { continue };
            let draw = |mode| {
                let mut ops = vec![Op::PushClip { rect: n.clip, radius: 0.0.into() }];
                let mut front = vec![(i, Vec2::ZERO)];
                let mut at = 0;
                while let Some((i, moved)) = front.get(at).copied() {
                    self.paint_node(i, moved, &mut ops, mode, &mut front);
                    at += 1;
                }
                ops.push(Op::Pop);
                ops
            };
            let (screen, shared) = (draw(PaintMode::Screen), draw(PaintMode::Shared));
            out.push(Ghost { id: n.id, screen, shared, middle: n.rect.center(), to, spring, left: Offset::at(1.0) });
        }
        self.nodes = now;
        self.ghosts.extend(out);
    }

    fn build(&mut self, mut el: El<A::Msg>, parent: Option<usize>, nth: usize, from: &Inherit, in_stack: bool) -> usize {
        let mut h = FxHasher::default();
        parent.map(|p| self.nodes[p].id).hash(&mut h);
        match &el.key {
            Some(k) => k.hash(&mut h),
            None => (nth, std::mem::discriminant(&el.kind)).hash(&mut h),
        }
        let id = h.finish();
        if let Some(again) = el.again.take() {
            if let Some(index) = self.move_over(again.at, id, parent, from, in_stack) {
                if let Some(new) = again.new {
                    self.check_kept(index, &new);
                }
                return index;
            }
            // It is somewhere else now, or looks different there.
            el = self.unbuild(again.at.0);
        }
        let mut children = std::mem::take(&mut el.children);
        if !self.opened.is_empty() || self.tip.is_some() || self.suggesting.is_some() {
            self.add_popup(id, &el, &mut children);
        }
        let entry = self.states.entry(id);
        let is_new = matches!(entry, std::collections::hash_map::Entry::Vacant(_));
        let state = entry.or_default();
        let composing = state.edit.composing.clone();
        state.draft.take_if(|(_, of)| !matches!(&el.kind, Kind::Input { value, .. } if value == of && el.commit.is_some()));
        if let (Kind::Input { value, .. }, Some((typed, _))) = (&mut el.kind, &state.draft) {
            value.clone_from(typed);
        }
        if is_new && el.autofocus {
            self.unfocused = self.focused.replace(id);
        }
        let here = Inherit {
            color: el.look.color.unwrap_or(from.color),
            secret: from.secret || el.secret,
            disabled: from.disabled || el.disabled,
        };
        let built = std::mem::replace(&mut el.built, true);
        if self.env.pseudo
            && !built
            && let Kind::Text(spans) = &mut el.kind
        {
            pseudo(spans);
        }
        if self.env.right_to_left && !built {
            // Code and other grids of letters go from left to right everywhere.
            if !el.look.cells {
                el.style.direction = taffy::Direction::Rtl;
            }
            // They are given from where reading starts.
            let style = &mut el.style;
            std::mem::swap(&mut style.padding.left, &mut style.padding.right);
            std::mem::swap(&mut style.margin.left, &mut style.margin.right);
        }
        if el.target && self.env.touch {
            let least = &mut el.style.min_size;
            for side in [&mut least.width, &mut least.height] {
                let least = if side.is_auto() { 0.0 } else { side.into_raw().value() };
                *side = length(least.max(44.0));
            }
        }
        if el.anchor.is_some() {
            // It is placed by hand, next to what it belongs to.
            el.style.position = taffy::Position::Absolute;
            let most = (self.env.size.height - 16.0).max(1.0) as f32;
            let own = el.style.max_size.height;
            el.style.max_size.height = length(if own.is_auto() { most } else { own.into_raw().value().min(most) });
            el.style.max_size.width = length((self.env.size.width - 16.0).max(1.0) as f32);
        }
        // One placed by its edges is placed in the whole box.
        if in_stack && el.style.position != taffy::Position::Absolute {
            el.style.grid_row = taffy::Line::from_line_index(1);
            el.style.grid_column = taffy::Line::from_line_index(1);
        }
        let stack = el.is_stack;
        if stack {
            // Never larger than the box itself, whatever is in it.
            el.style.grid_template_columns = vec![minmax(length(0.0_f32), fr(1.0_f32))];
            el.style.grid_template_rows = vec![minmax(length(0.0_f32), fr(1.0_f32))];
        }
        if parent.is_none() {
            el.style.size = taffy::Size::from_lengths(self.env.size.width as f32, self.env.size.height as f32);
        }
        if let Kind::Code { value, .. } = &el.kind {
            let (cell, line) = self.shared.borrow_mut().text.letter(&el.look, self.env.text_scale);
            (state.code.cell, state.code.line) = (cell, line.round().max(1.0));
            state.code.show(value);
        }
        if el.lines.is_some() {
            // A line of its own font, and whole pixels, so that lines touch.
            let line = self.shared.borrow_mut().text.letter(&el.look, self.env.text_scale).1.round().max(1.0) as f32;
            if let Kind::List { row_height, .. } = &mut el.kind {
                *row_height = line;
            }
        }
        let text_scale = self.env.text_scale;
        let lines = el.lines.is_some();
        // Only the rows in sight, a few around them, and those that the app keeps. With each comes how tall the rows above it
        // are that aren't built.
        let mut content = 0.0;
        let mut numbers: Vec<(usize, f64)> = Vec::new();
        let rows: Vec<El<A::Msg>> = match &el.kind {
            Kind::List { count, row_height, row, fitted } => {
                let tall = state.height.unwrap_or(self.env.size.height);
                let gap = if *fitted { f64::from(el.style.gap.height.into_raw().value()) } else { 0.0 };
                state.rows.truncate(*count);
                let known = &state.rows;
                let guess = f64::from(*row_height).max(1.0);
                let each = |i: usize| known.get(i).filter(|h| **h >= 0.0).map_or(guess, |h| f64::from(*h)) + gap;
                content = if *fitted { ((0..*count).map(each).sum::<f64>() - gap).max(0.0) } else { guess * *count as f64 };
                let most = (content + pad(&el.style) - tall).max(0.0);
                let scroll = if el.stick_to_end && !state.unstuck { most } else { state.scroll.min(most) };
                let (first, last) = if *fitted {
                    let (mut first, mut above) = (0, 0.0);
                    while first < *count && above + each(first) < scroll - 200.0 {
                        above += each(first);
                        first += 1;
                    }
                    let (mut last, mut y) = (first, above);
                    while last < *count && y < scroll + tall + 200.0 {
                        y += each(last);
                        last += 1;
                    }
                    (first, last)
                } else {
                    let first = ((scroll / guess) as usize).saturating_sub(3).min(*count);
                    (first, (((scroll + tall) / guess).ceil() as usize + 3).min(*count))
                };
                // Rows with selected text stay, so it can be copied. Lines are known without that.
                let (first, last) = self.selected.as_ref().filter(|_| !lines).map_or((first, last), |s| s.widen(id, first, last, *count));
                let mut kept: Vec<usize> = el.kept_rows.iter().copied().filter(|r| r < count && !(first..last).contains(r)).collect();
                kept.sort_unstable();
                kept.dedup();
                let (before, after) = kept.split_at(kept.partition_point(|r| *r < first));
                let (mut next, mut skipped) = (0, 0.0);
                for r in before.iter().copied().chain(first..last).chain(after.iter().copied()) {
                    skipped += if *fitted { (next..r).map(each).sum() } else { guess * (r - next) as f64 };
                    numbers.push((r, skipped));
                    next = r + 1;
                }
                let (row, fitted, height) = (row.clone(), *fitted, *row_height);
                let (line_look, source) = (&el.look, el.source);
                numbers
                    .iter()
                    .map(|&(i, _)| {
                        let mut r = row(i);
                        r.key.get_or_insert_with(|| i.to_string());
                        if lines {
                            (r.look, r.source) = (crate::el::line_of(line_look, height / (line_look.size * text_scale)), source);
                        }
                        if fitted { r.fixed() } else { r.h(height).fixed() }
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
            wide: 0.0,
            shown: None,
            page: None,
            short: false,
            row: None,
            skipped: 0.0,
            popup_of: None,
            links: Vec::new(),
            composing,
            wrong: Vec::new(),
            words: 0,
            layout: NodeId::from(0u64),
            many: 1,
            calm: false,
            width: -1.0,
            layer: false,
            whole: false,
            special: false,
            kept: None,
        });
        let kids: Vec<usize> =
            children.into_iter().chain(rows).enumerate().map(|(i, c)| self.build(c, Some(index), i, &here, stack)).collect();
        self.loose.extend(kids.iter().filter(|k| self.nodes[**k].el.anchor.is_some()).map(|k| self.nodes[*k].layout));
        let rows = kids.len() - numbers.len();
        for (k, (row, skipped)) in kids[rows..].iter().zip(numbers) {
            (self.nodes[*k].row, self.nodes[*k].skipped) = (Some(row), skipped);
        }
        self.nodes[index].children = kids;
        self.keep_layout(index);
        self.adopt_popup(index);
        self.any_front |= self.nodes[index].is_front();
        if self.nodes[index].el.motion.is_some()
            || self.nodes[index].el.film.is_some()
            || self.nodes[index].el.video.is_some()
            || matches!(self.nodes[index].el.kind, Kind::Live(_))
        {
            self.moving.push(index);
        }
        self.ids.insert(id, index);
        let n = &self.nodes[index];
        let own = matches!(n.el.kind, Kind::Box | Kind::Text(_) | Kind::Image { .. } | Kind::Canvas(_) | Kind::Icon { .. });
        let plain = own
            && !in_stack
            && !n.el.scroll
            && !n.el.scroll_x
            && n.el.popup.is_none()
            && n.el.tooltip.is_none()
            && n.el.suggests.is_none()
            && n.el.anchor.is_none();
        let calm = plain && self.twins.last() != Some(&n.layout) && n.children.iter().all(|c| self.nodes[*c].calm);
        let many = self.nodes.len() - index;
        let n = &mut self.nodes[index];
        (n.calm, n.many, n.layer, n.kept) = (calm, many, n.el.layer, n.el.kept);
        let links = || matches!(&n.el.kind, Kind::Text(s) if s.iter().any(|s| s.link.is_some()));
        n.special = !own || n.el.more.is_some() || n.el.scroll || n.el.scroll_x || links();
        if n.special {
            self.special.push(index);
        }
        if n.kept.is_some() {
            self.keeps.push(index);
        }
        index
    }

    /// Takes an element and all in it from the last build as it was. None when it has to be built again after all.
    fn move_over(&mut self, at: (usize, usize), id: u64, parent: Option<usize>, from: &Inherit, in_stack: bool) -> Option<usize> {
        let old = self.before[at.0].as_ref().expect("what is known is there once");
        let here = (old.el.look.color.unwrap_or(from.color), from.secret || old.el.secret, from.disabled || old.el.disabled);
        if in_stack || old.id != id || (old.color, old.secret, old.disabled) != here {
            return None;
        }
        // Another one with this id was built already.
        if self.index(id).is_some() {
            return None;
        }
        let index = self.nodes.len();
        let to = |i: usize| i - at.0 + index;
        for i in at.0..at.0 + at.1 {
            let mut n = self.before[i].take().expect("what is known is there once");
            n.parent = if i == at.0 { parent } else { n.parent.map(to) };
            let now = to(i);
            if now != i {
                n.children.iter_mut().for_each(|c| *c = to(*c));
                if let Some(at) = self.tree.get_node_context_mut(n.layout) {
                    *at = now;
                }
            }
            if n.special {
                self.special.push(now);
                self.any_front |= n.is_front();
                if n.el.motion.is_some() || n.el.film.is_some() || n.el.video.is_some() || matches!(n.el.kind, Kind::Live(_)) {
                    self.moving.push(now);
                }
            }
            if n.kept.is_some() {
                self.keeps.push(now);
            }
            if now != i {
                self.ids.insert(n.id, now);
            }
            n.whole = i == at.0;
            if n.whole {
                // The list it is in says it anew.
                (n.row, n.skipped) = (None, 0.0);
            }
            self.nodes.push(n);
        }
        Some(index)
    }

    /// The element from the last build, with all that was in it.
    fn unbuild(&mut self, i: usize) -> El<A::Msg> {
        let n = self.before[i].take().expect("what is known is there once");
        let mut el = n.el;
        el.children = n.children.into_iter().map(|c| self.unbuild(c)).collect();
        el
    }

    /// Finds what [`El::keep`] wasn't told of.
    fn check_kept(&self, i: usize, new: &El<A::Msg>) {
        let n = &self.nodes[i];
        let old = &n.el;
        let words = |el: &El<A::Msg>| if let Kind::Text(s) = &el.kind { s.clone() } else { Vec::new() };
        let same = (self.env.pseudo || words(old) == words(new))
            && old.look == new.look
            && (&old.role, &old.label, old.disabled, old.checked) == (&new.role, &new.label, new.disabled, new.checked)
            && (new.kept.is_some() || old.kept.is_some() || old.key == new.key)
            && n.children.len() == new.children.len();
        assert!(
            same,
            "{}:{}: this was kept with `keep`, but it shows something else than before. `of` has to have all that it is made of.",
            new.source.file, new.source.line
        );
        for (c, new) in n.children.iter().zip(&new.children) {
            // One kept inside of it is only looked at when it was made.
            match &new.again {
                Some(a) => a.new.iter().for_each(|new| self.check_kept(*c, new)),
                None => self.check_kept(*c, new),
            }
        }
    }

    /// The layouts of what is in an element, without what is placed beside everything else.
    fn inside(&self, i: usize) -> Vec<NodeId> {
        self.nodes[i].children.iter().map(|k| &self.nodes[*k]).filter(|n| n.el.anchor.is_none()).map(|n| n.layout).collect()
    }

    fn set_inside(&mut self, node: NodeId, ids: &[NodeId]) {
        let same = self.tree.child_count(node) == ids.len() && self.tree.child_ids(node).eq(ids.iter().copied());
        if !same {
            self.tree.set_children(node, ids).expect("nodes of this tree");
        }
    }

    /// Finds the layout an element had before, and marks it only when something about it changed: what is left alone
    /// doesn't have to be laid out again.
    fn keep_layout(&mut self, index: usize) {
        if self.nodes[index].el.spelled.is_some() {
            self.nodes[index].wrong = self.misspelled(index);
        }
        let ids = if self.nodes[index].children.is_empty() { Vec::new() } else { self.inside(index) };
        let n = &self.nodes[index];
        let leaf = matches!(n.el.kind, Kind::Text(_) | Kind::Input { .. } | Kind::Code { .. } | Kind::Image { .. }) && ids.is_empty();
        let mut words = 0;
        let content = match &n.el.kind {
            _ if !leaf => 0,
            Kind::Image { image, .. } => u64::from(image.width()) << 32 | u64::from(image.height()),
            Kind::Code { look, .. } => self.states.get(&n.id).map_or(0, |s| s.code.size(look).1.to_bits()),
            kind => {
                words = ask(n, &self.env).key();
                let one_line =
                    n.el.look.cut.is_some() || n.el.look.cells || n.el.look.no_wrap || matches!(kind, Kind::Input { multiline: false, .. });
                let mut h = FxHasher::default();
                (words, one_line, matches!(kind, Kind::Input { .. })).hash(&mut h);
                h.finish()
            }
        };
        let key = (n.id, n.el.anchor.is_some());
        let twin = self.index(n.id).is_some_and(|i| i != index);
        // Taffy 0.17 goes on laying out what was placed freely in a box when the last of it is gone, so that box starts anew.
        let empties = |k: &Kept| ids.is_empty() && !self.tree.hoisted_children(k.node).expect("a node of this tree").is_empty();
        let node = match self.kept.get_mut(&key).filter(|k| k.leaf == leaf && !twin && !empties(k)) {
            Some(k) => {
                // Taffy only fails for nodes that aren't in the tree, and what is kept is.
                if self.tree.style(k.node).expect("a node of this tree") != &n.el.style {
                    self.tree.set_style(k.node, n.el.style.clone()).expect("a node of this tree");
                }
                k.turn = self.turn;
                if std::mem::replace(&mut k.content, content) != content {
                    self.tree.mark_dirty(k.node).expect("a node of this tree");
                }
                if let Some(at) = self.tree.get_node_context_mut(k.node) {
                    *at = index;
                }
                k.node
            }
            None => {
                let style = n.el.style.clone();
                let node =
                    if leaf { self.tree.new_leaf_with_context(style, index) } else { self.tree.new_leaf(style) }.expect("a new node");
                let new = Kept { node, leaf, content, turn: self.turn };
                match self.kept.insert(key, new) {
                    // Another one has this id already. It is only there this time.
                    Some(other) if twin => {
                        self.kept.insert(key, other);
                        self.twins.push(node);
                    }
                    Some(old) => {
                        self.tree.remove(old.node).expect("a node of this tree");
                    }
                    None => {}
                }
                node
            }
        };
        if n.parent.is_some() {
            self.set_inside(node, &ids);
        }
        let n = &mut self.nodes[index];
        (n.layout, n.words) = (node, words);
    }

    fn measure(&mut self, root: usize) {
        let Self { nodes, tree, env, shared, states, .. } = self;
        let text = &mut shared.borrow_mut().text;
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
                    // What is known is the whole box. What is in it has the room without its padding and border.
                    let inside = |known: Option<f32>, room| match room {
                        AvailableSpace::Definite(w) => known.map(|_| w.max(0.0)),
                        _ => known,
                    };
                    let known = taffy::Size { width: inside(known.width, room.width), height: inside(known.height, room.height) };
                    let Some(node) = node.map(|i| &nodes[*i]) else { return taffy::Size::ZERO };
                    if let Kind::Image { image, .. } = &node.el.kind {
                        let (w, h) = (image.width() as f32, image.height() as f32);
                        // As large as its pixels, smaller when there is less room, always in its own shape.
                        let width = known.width.or(known.height.map(|k| k * w / h)).unwrap_or_else(|| match room.width {
                            AvailableSpace::Definite(room) => w.min(room),
                            _ => w,
                        });
                        return taffy::Size { width, height: known.height.unwrap_or(width * h / w) };
                    }
                    if let (Kind::Code { look, .. }, Some(s)) = (&node.el.kind, states.get(&node.id)) {
                        return taffy::Size {
                            width: known.width.unwrap_or(0.0),
                            height: known.height.unwrap_or(s.code.size(look).1 as f32),
                        };
                    }
                    let words = || Cow::Owned(ask(node, env));
                    let one_line = node.el.look.cut.is_some()
                        || node.el.look.cells
                        || node.el.look.no_wrap
                        || matches!(node.el.kind, Kind::Input { multiline: false, .. });
                    let wrap = match (known.width, room.width) {
                        _ if one_line => None,
                        // Boxes end on whole pixels, which may take a part of one away, and the text has to fit then as well.
                        (Some(w), _) | (None, AvailableSpace::Definite(w)) => Some((w + 0.01).floor()),
                        (None, AvailableSpace::MinContent) => Some(0.0),
                        (None, AvailableSpace::MaxContent) => None,
                    };
                    if matches!(node.el.kind, Kind::Input { .. }) {
                        let page = text.page(node.words, words, wrap);
                        return taffy::Size { width: known.width.unwrap_or(0.0), height: known.height.unwrap_or(page.height().ceil()) };
                    }
                    let layout = if wrap == Some(0.0) {
                        // As narrow as its longest word.
                        let whole = text.layout_known(node.words, words, None);
                        let widest = whole.calculate_content_widths().min.ceil();
                        text.layout_known(node.words, words, Some(widest))
                    } else {
                        text.layout_known(node.words, words, wrap)
                    };
                    // As wide as its longest line, unless it wants the whole room as soon as it needs a second one.
                    let all = match wrap {
                        Some(w) if node.el.look.wrap_wide && w > 0.0 && layout.calculate_content_widths().max.ceil() > w => {
                            known.width.or(room.width.into_option()).unwrap_or(w)
                        }
                        _ => layout.width().ceil(),
                    };
                    taffy::Size { width: known.width.unwrap_or(all), height: known.height.unwrap_or(layout.height().ceil()) }
                },
            )
        })
        .expect("the root of this tree");
    }

    fn place(&mut self, i: usize, origin: Point, clip: Rect) {
        let Ok(l) = self.tree.layout(self.nodes[i].layout).copied() else { return };
        let mut local = Point::new(f64::from(l.location.x), f64::from(l.location.y));
        local.y += self.nodes[i].skipped;
        let size = Size::new(f64::from(l.size.width), f64::from(l.size.height));
        if let Some(anchor) = self.nodes[i].el.anchor {
            local = self.anchored(i, anchor, size) - origin.to_vec2();
            self.learn_room(i, anchor);
        }
        if self.nodes[i].el.stays {
            local.x += self.kept_in_sight(i, Rect::from_origin_size(origin + local.to_vec2(), size));
        }
        let rect = Rect::from_origin_size(origin + local.to_vec2(), size);
        let clip = if self.nodes[i].layer { Rect::from_origin_size(Point::ZERO, self.env.size) } else { clip };
        let n = &mut self.nodes[i];
        n.whole &= n.rect == rect && n.clip == clip;
        if n.whole {
            n.local = local;
            return;
        }
        let children = std::mem::take(&mut n.children);
        let mut inner = rect.origin();
        let mut inner_clip = if self.nodes[i].el.clip { clip.intersect(rect) } else { clip };
        if self.nodes[i].el.scroll_x {
            let rights = children.iter().filter_map(|c| {
                let l = self.tree.layout(self.nodes[*c].layout).ok()?;
                (!self.nodes[*c].el.layer).then_some(f64::from(l.location.x + l.size.width))
            });
            let own = self.own_size(i).map_or(0.0, |s| s.0 + f64::from(l.padding.left + l.border.left));
            let wide = if self.starts_right(i) {
                // There it goes on to the left.
                let lefts =
                    children.iter().filter(|c| !self.nodes[**c].el.layer).filter_map(|c| self.tree.layout(self.nodes[*c].layout).ok());
                let least = lefts.fold(f64::from(l.padding.left + l.border.left), |x, l| x.min(f64::from(l.location.x)));
                (size.width - least).max(own + f64::from(l.padding.right + l.border.right)) + f64::from(l.padding.left + l.border.left)
            } else {
                rights.fold(own, f64::max) + f64::from(l.padding.right + l.border.right)
            };
            self.nodes[i].wide = wide;
            let from_right = self.starts_right(i);
            if let Some(s) = self.states.get_mut(&self.nodes[i].id) {
                s.scroll_x = s.scroll_x.clamp(0.0, (wide - size.width).max(0.0));
                inner.x += if from_right { s.scroll_x } else { -s.scroll_x };
            }
            inner_clip = clip.intersect(rect);
        }
        if self.nodes[i].el.scroll {
            let below = f64::from(l.padding.bottom + l.border.bottom);
            let list = matches!(self.nodes[i].el.kind, Kind::List { .. });
            if list {
                self.learn_rows(i, &children);
                self.nodes[i].content += f64::from(l.padding.top + l.border.top) + below;
            } else {
                let bottoms = children.iter().filter_map(|c| {
                    let c = &self.nodes[*c];
                    let l = self.tree.layout(c.layout).ok()?;
                    (!c.el.layer).then_some(f64::from(l.location.y + l.size.height))
                });
                let own = self.own_size(i).map_or(0.0, |s| s.1 + f64::from(l.padding.top + l.border.top));
                self.nodes[i].content = bottoms.fold(own, f64::max) + below;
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
            inner_clip = inner_clip.intersect(rect);
        }
        let lines = if self.nodes[i].el.baseline { children.iter().map(|c| self.first_line(*c)).collect() } else { Vec::new() };
        let lowest = lines.iter().flatten().fold(0.0, |a: f64, b| a.max(*b));
        let n = &mut self.nodes[i];
        (n.rect, n.clip, n.local) = (rect, clip, local);
        if let Some(s) = self.states.get_mut(&n.id) {
            s.place = rect;
        }
        for (k, c) in children.iter().enumerate() {
            let down = lines.get(k).copied().flatten().map_or(0.0, |l| lowest - l);
            self.place(*c, inner + Vec2::new(0.0, down), inner_clip);
        }
        self.nodes[i].children = children;
    }

    /// How far something that stays at the start of a box has to move to be seen there, when it would be at this place.
    fn kept_in_sight(&self, i: usize, at: Rect) -> f64 {
        let Some(parent) = self.nodes[i].parent else { return 0.0 };
        let Some(b) = self.up(parent, |n| n.el.scroll_x) else { return 0.0 };
        let edge = self.nodes[b].el.look.border.map_or(0.0, |b| f64::from(b.0));
        let (seen, row) = (self.nodes[b].rect.inflate(-edge, 0.0), self.nodes[parent].rect);
        if self.starts_right(b) {
            (seen.x1.max(row.x0 + at.width()) - at.x1).min(0.0)
        } else {
            (seen.x0.min(row.x1 - at.width()) - at.x0).max(0.0)
        }
    }

    /// How far below the top of its parent the first line of text in an element stands.
    fn first_line(&self, i: usize) -> Option<f64> {
        let l = self.tree.layout(self.nodes[i].layout).ok()?;
        let n = &self.nodes[i];
        let y = f64::from(l.location.y);
        if matches!(n.el.kind, Kind::Text(_) | Kind::Input { .. }) {
            let ask = ask(n, &self.env);
            let text = &mut self.shared.borrow_mut().text;
            let page = matches!(n.el.kind, Kind::Input { .. }).then(|| text.page(ask.key(), || Cow::Borrowed(&ask), Some(f32::MAX)));
            let layout = page.map_or_else(|| text.layout(&ask, None), |p| p.paragraphs[0].layout.clone());
            return Some(y + f64::from(l.padding.top + l.border.top) + f64::from(layout.lines().next()?.metrics().baseline));
        }
        n.children.iter().filter(|c| !self.nodes[**c].el.layer).find_map(|c| self.first_line(*c)).map(|b| y + b)
    }

    /// How large the text of an editor is.
    fn own_size(&self, i: usize) -> Option<(f64, f64)> {
        if let Kind::Code { look, .. } = &self.nodes[i].el.kind { Some(self.code(i)?.size(look)) } else { None }
    }

    /// Remembers how tall the rows of a list turned out, and keeps what is in sight where it was.
    fn learn_rows(&mut self, i: usize, children: &[usize]) {
        let Kind::List { row_height, fitted: true, count, .. } = self.nodes[i].el.kind else { return };
        let gap = f64::from(self.nodes[i].el.style.gap.height.into_raw().value());
        let tall: Vec<(usize, f64, f32)> = children
            .iter()
            .map(|c| &self.nodes[*c])
            .filter_map(|n| Some((n.row.filter(|r| *r < count)?, n.skipped, self.tree.layout(n.layout).ok()?.size.height)))
            .collect();
        let Some(s) = self.states.get_mut(&self.nodes[i].id) else { return };
        // How tall those above it are that are built.
        let mut built = 0.0;
        let mut changed = false;
        for (at, skipped, h) in tall {
            if s.rows.len() <= at {
                s.rows.resize(at + 1, -1.0);
            }
            let was = if s.rows[at] >= 0.0 { s.rows[at] } else { row_height };
            let by = f64::from(h - was);
            if by.abs() > 0.25 {
                changed = true;
                if skipped + built + f64::from(was) <= s.scroll {
                    s.scroll += by;
                }
            }
            s.rows[at] = h;
            built += f64::from(h) + gap;
        }
        if changed {
            self.dirty = true;
        }
    }

    /// Settles what every piece of text looks like at its final width.
    fn lay_text(&mut self) {
        let mut next = 0;
        while next < self.nodes.len() {
            let i = next;
            next += if self.nodes[i].whole { self.nodes[i].many } else { 1 };
            if self.nodes[i].whole {
                continue;
            }
            let Self { nodes, env, states, shared, .. } = self;
            let text = &mut shared.borrow_mut().text;
            let node = &nodes[i];
            let width = inner(node).width() as f32;
            // One that was kept has its text already.
            if node.width == width && node.shown.is_some() && matches!(node.el.kind, Kind::Text(_)) {
                continue;
            }
            let mut short = false;
            let shown = match &node.el.kind {
                Kind::Text(_) if node.el.look.cut.is_some() => {
                    let ask = ask(node, env);
                    let shown = text.truncated(&ask, width);
                    short = !Rc::ptr_eq(&shown, &text.layout(&ask, None));
                    shown
                }
                Kind::Text(_) => text.layout_known(
                    node.words,
                    || Cow::Owned(ask(node, env)),
                    (!node.el.look.cells && !node.el.look.no_wrap).then_some(width),
                ),
                Kind::Input { value, multiline, .. } => {
                    let page = text.page(node.words, || Cow::Owned(ask(node, env)), multiline.then_some(width));
                    if let Some(s) = states.get_mut(&node.id) {
                        s.edit.whole.clone_from(&node.el.whole);
                        s.edit.masked = node.el.secret;
                        s.edit.settle(value, &page);
                    }
                    self.nodes[i].page = Some(page);
                    continue;
                }
                _ => continue,
            };
            self.nodes[i].shown = Some(shown);
            self.nodes[i].width = width;
            self.nodes[i].short = short;
        }
    }

    fn follow_focus(&mut self) {
        // A dialog takes the keyboard while it is open, and gives it back.
        while let Some((id, before)) = self.fronts.last().copied() {
            if self.index(id).is_some_and(|i| self.nodes[i].is_front()) {
                break;
            }
            self.fronts.pop();
            self.focused = before;
        }
        if let Some(f) = self.front().filter(|f| self.fronts.iter().all(|(id, _)| *id != self.nodes[*f].id)) {
            let id = self.nodes[f].id;
            let inside = self.focused.and_then(|x| self.index(x)).is_some_and(|i| self.up(i, |n| n.id == id).is_some());
            // Its own field may have taken the keyboard already.
            self.fronts.push((id, if inside { self.unfocused } else { self.focused }));
            if !inside {
                self.focused = None;
            }
        }
        self.unfocused = None;
        if let Some(key) = self.want_focus.take()
            && let Some(n) = self.nodes.iter().find(|n| n.el.key.as_deref() == Some(&key))
        {
            self.focused = Some(n.id);
        }
        if self.focused.is_some_and(|id| !self.can_focus(id)) {
            self.focused = None;
        }
    }

    fn fill_of(&self, n: &Node<A::Msg>) -> Option<Color> {
        let l = &n.el.look;
        let pressed = self.pressed == Some(n.id) && self.hover_within(n.id);
        match () {
            () if pressed && l.press_fill.is_some() => l.press_fill,
            () if l.hover_fill.is_some() && self.hovered(n) => l.hover_fill,
            () if l.group_hover_fill.is_some() && self.group_hovered(n) => l.group_hover_fill,
            () if self.env.desktop && l.desktop_fill.is_some() => l.desktop_fill,
            () => l.fill,
        }
    }

    /// Whether it looks as it does under the pointer.
    fn hovered(&self, n: &Node<A::Msg>) -> bool {
        // What has its menu open does too.
        let open = self.states.get(&n.id).is_some_and(|s| s.open.is_some_and(|o| o.at.is_none()));
        open || !n.disabled && self.pressed.is_none_or(|p| p == n.id) && self.hover_within(n.id)
    }

    fn group_hovered(&self, n: &Node<A::Msg>) -> bool {
        self.group_of(n).is_some_and(|g| self.hover_within(self.nodes[g].id))
    }

    /// The colour that the pointer gives the text in an element; `above` is the one it gives what the element is in.
    fn lit(&self, n: &Node<A::Msg>, above: Option<Color>) -> Option<Color> {
        let l = &n.el.look;
        match () {
            () if l.hover_color.is_some() && self.hovered(n) => l.hover_color,
            () if l.group_hover_color.is_some() && self.group_hovered(n) => l.group_hover_color,
            () if l.color.is_some() => None,
            () => above,
        }
    }

    /// The text of an element in another colour, in the same lines.
    fn text_in(&self, n: &Node<A::Msg>, color: Color) -> Rc<TextLayout> {
        let ask = Ask { color, ..ask(n, &self.env) };
        let (look, text) = (&n.el.look, &mut self.shared.borrow_mut().text);
        if look.cut.is_some() {
            text.truncated(&ask, n.width)
        } else {
            text.layout(&ask, (!look.cells && !look.no_wrap).then_some(n.width))
        }
    }

    /// The same for what is in a field. What it says while it is empty has a colour of its own.
    fn page_in(&self, n: &Node<A::Msg>, color: Color) -> Rc<Page> {
        let multiline = matches!(n.el.kind, Kind::Input { multiline: true, .. });
        let ask = Ask { color, ..ask(n, &self.env) };
        let width = multiline.then_some(inner(n).width() as f32);
        self.shared.borrow_mut().text.page(ask.key(), || Cow::Borrowed(&ask), width)
    }

    pub(crate) fn hover_within(&self, id: u64) -> bool {
        self.is_within(self.hover, id)
    }

    /// The keyboard is on it or on something in it.
    fn focus_within(&self, id: u64) -> bool {
        self.is_within(self.focused, id)
    }

    fn is_within(&self, what: Option<u64>, id: u64) -> bool {
        let mut at = what.and_then(|h| self.index(h));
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
        for k in 0..self.moving.len() {
            let n = &self.nodes[self.moving[k]];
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
                        scale: Offset::default(),
                        colors: Default::default(),
                    };
                    if let Some(e) = enter.filter(|_| !still) {
                        m.x = Offset::at(e.from.x);
                        m.y = Offset::at(e.from.y);
                        m.opacity = Offset::at(e.opacity - 1.0);
                        m.scale = Offset::at(e.scale - 1.0);
                    }
                    s.motion = Some(Box::new(m));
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
                // What stays in sight is over what goes by.
                let children = || self.nodes[i].children.iter().rev().copied();
                stack.extend(children().filter(|c| self.nodes[*c].el.stays));
                stack.extend(children().filter(|c| !self.nodes[*c].el.stays));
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

    pub(crate) fn hit(&self, p: Point) -> Option<usize> {
        self.order().into_iter().rev().find(|i| {
            let n = &self.nodes[*i];
            let e = &n.el;
            let solid = e.look.fill.is_some()
                || e.look.desktop_fill.is_some()
                || e.look.paint.is_some()
                || !matches!(e.kind, Kind::Box)
                || pressable(n)
                || e.scroll
                || e.scroll_x
                || e.on_drag.is_some()
                || e.on_zoom.is_some()
                || e.on_hover.is_some()
                || e.on_point.is_some()
                || e.middle.is_some()
                || e.on_drop.is_some()
                || e.on_files_over.is_some()
                || e.carries.is_some()
                || e.takes.is_some()
                || e.on_text.is_some()
                || e.moves_window
                || e.tooltip.is_some();
            solid && !e.passive && n.rect.contains(p) && n.clip.contains(p)
        })
    }

    pub(crate) fn up(&self, from: usize, test: impl Fn(&Node<A::Msg>) -> bool) -> Option<usize> {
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
        // What is left of the last build shows an element that isn't the one.
        self.ids.get(&id).copied().filter(|i| self.nodes.get(*i).is_some_and(|n| n.id == id))
    }

    /// The menu or dialog in front, if there is one.
    pub(crate) fn front(&self) -> Option<usize> {
        if !self.any_front {
            return None;
        }
        self.order().into_iter().rev().find(|i| self.nodes[*i].is_front())
    }

    /// What Tab goes through, in order: only what is in the dialog in front when there is one.
    pub(crate) fn focus_order(&self) -> Vec<u64> {
        let front = self.front();
        let inside = |i: usize| front.is_none_or(|f| self.up(i, |n| n.id == self.nodes[f].id).is_some());
        let mut out = Vec::new();
        for (i, n) in self.nodes.iter().enumerate().filter(|(i, _)| inside(*i)) {
            if focusable(n) {
                out.push(n.id);
            }
            if self.up(i, |n| n.disabled).is_none() {
                out.extend(n.links.iter().map(|l| l.id));
            }
        }
        out
    }

    pub(crate) fn can_focus(&self, id: u64) -> bool {
        self.index(id).is_some_and(|i| focusable(&self.nodes[i])) || self.link(id).is_some()
    }

    pub(crate) fn scroll_of(&self, i: usize) -> Option<(f64, f64)> {
        let n = &self.nodes[i];
        let most = (n.content - n.rect.height()).max(0.0);
        n.el.scroll.then(|| (self.states.get(&n.id).map_or(0.0, |s| s.scroll), most))
    }

    pub(crate) fn scroll_to(&mut self, i: usize, y: f64) {
        self.stop_glide(i, false);
        self.put_scroll(i, y);
    }

    /// The same for what is on its way there.
    pub(crate) fn put_scroll(&mut self, i: usize, y: f64) {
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
        self.show_scroll_bar(i, false);
        self.redraw = true;
        if self.nodes.iter().any(|n| matches!(n.el.kind, Kind::List { .. })) {
            self.dirty = true;
        } else {
            self.place(0, Point::ZERO, Rect::from_origin_size(Point::ZERO, self.env.size));
            self.retarget();
        }
    }

    /// Whether what is in it starts on the right and goes on to the left.
    fn starts_right(&self, i: usize) -> bool {
        self.env.right_to_left && !self.nodes[i].el.look.cells
    }

    /// How much of it is out of sight on the left, and how much could be.
    pub(crate) fn scroll_x_of(&self, i: usize) -> Option<(f64, f64)> {
        let n = &self.nodes[i];
        let most = (n.wide - n.rect.width()).max(0.0);
        let gone = self.states.get(&n.id).map_or(0.0, |s| s.scroll_x);
        n.el.scroll_x.then_some((if self.starts_right(i) { most - gone } else { gone }, most))
    }

    pub(crate) fn scroll_x_to(&mut self, i: usize, x: f64) {
        self.stop_glide(i, true);
        self.put_scroll_x(i, x);
    }

    pub(crate) fn put_scroll_x(&mut self, i: usize, x: f64) {
        let Some((_, most)) = self.scroll_x_of(i) else { return };
        let from_right = self.starts_right(i);
        if let Some(s) = self.states.get_mut(&self.nodes[i].id) {
            let x = x.clamp(0.0, most);
            let was = std::mem::replace(&mut s.scroll_x, if from_right { most - x } else { x });
            self.dirty = true;
            if (s.scroll_x - was).abs() >= 0.001 {
                self.show_scroll_bar(i, true);
            }
        }
    }

    pub(crate) fn press(&mut self, i: usize) {
        self.press_with(i, Mods::default());
    }

    fn press_with(&mut self, i: usize, mods: Mods) {
        if self.nodes[i].disabled {
            return;
        }
        if let Some(act) = self.nodes[i].el.act {
            return self.act(act);
        }
        if let Some(owner) = self.up(i, |n| n.el.beside).and_then(|b| self.nodes[b].parent).map(|o| self.nodes[o].id) {
            self.hush(owner, true);
            return self.nodes[i].el.press.clone().into_iter().for_each(|m| self.send(m));
        }
        let id = self.nodes[i].id;
        if self.nodes[i].el.popup.as_ref().is_some_and(|p| !p.context) {
            self.toggle_popup(id, None);
        }
        let el = &self.nodes[i].el;
        if let Some(m) = el.press.clone().or_else(|| Some(el.press_with.as_ref()?(mods))) {
            self.emit(i, m);
        }
    }

    /// Sends a message from an element, which closes the popup it is in.
    pub(crate) fn emit(&mut self, i: usize, m: A::Msg) {
        if self.up(i, |n| n.el.stays_open).is_none() && self.up(i, |n| n.popup_of.is_some()).is_some() {
            self.close_popups();
        }
        self.send(m);
    }

    /// The editor that has the keyboard.
    fn editor(&self) -> Option<usize> {
        self.index(self.focused?).filter(|i| self.code(*i).is_some())
    }

    fn field(&self) -> Option<usize> {
        let i = self.index(self.focused?)?;
        matches!(self.nodes[i].el.kind, Kind::Input { .. }).then_some(i)
    }

    fn change(&mut self, i: usize, value: String, caret: usize) {
        let id = self.nodes[i].id;
        if let Some(s) = self.states.get_mut(&id) {
            s.edit.pending = Some(caret..caret);
            (s.hushed, s.option) = (false, None);
            if let (Some(_), Kind::Input { value: before, .. }) = (&self.nodes[i].el.commit, &self.nodes[i].el.kind) {
                let of = s.draft.take().map_or_else(|| before.clone(), |d| d.1);
                s.draft = Some((value.clone(), of));
                self.dirty = true;
            }
        }
        self.redraw = true;
        if let Some(f) = self.nodes[i].el.input.clone() {
            let m = f(value);
            self.send(m);
        }
    }

    /// Tells the app what was typed in a field that waits for Enter.
    fn enter(&mut self, id: u64) {
        let Some((typed, _)) = self.states.get_mut(&id).and_then(|s| s.draft.take()) else { return };
        self.dirty = true;
        if let Some(m) = self.index(id).filter(|i| !self.nodes[*i].disabled).and_then(|i| Some(self.nodes[i].el.commit.as_ref()?(typed))) {
            self.send(m);
        }
    }

    pub(crate) fn unfinished(&self, id: u64) -> bool {
        self.states.get(&id).is_some_and(|s| s.draft.is_some())
    }

    /// The same for those the keyboard has left.
    fn leave_fields(&mut self) {
        let left: Vec<u64> = self
            .states
            .iter()
            .filter(|(id, s)| s.draft.is_some() && self.focused != Some(**id))
            // A menu on it only borrows the keyboard.
            .filter(|(id, _)| self.fronts.iter().all(|(_, before)| *before != Some(**id)))
            .map(|(id, _)| *id)
            .collect();
        left.into_iter().for_each(|id| self.enter(id));
    }

    /// The element that isn't a field but takes what is typed.
    fn typist(&self) -> Option<usize> {
        self.index(self.focused?).filter(|i| self.nodes[*i].el.on_text.is_some() && !self.nodes[*i].disabled)
    }

    /// What takes a pasted file or picture.
    fn paster(&self) -> Option<usize> {
        self.up(self.index(self.focused?)?, |n| n.el.on_paste.is_some()).filter(|i| !self.nodes[*i].disabled)
    }

    /// What takes files that are let go here. When the system doesn't say where, only one thing in front may.
    fn taker(&self, at: Option<Point>) -> Option<usize> {
        let takes = |n: &Node<A::Msg>| n.el.on_drop.is_some() && !n.disabled;
        if let Some(at) = at {
            return self.hit(at).and_then(|i| self.up(i, takes));
        }
        let front = self.front().map(|f| self.nodes[f].id);
        let inside = |i: usize| front.is_none_or(|id| self.up(i, |n| n.id == id).is_some());
        let mut all = (0..self.nodes.len()).filter(|i| takes(&self.nodes[*i]) && inside(*i));
        all.next().filter(|_| all.next().is_none())
    }

    fn hold_over(&mut self, now: Option<usize>) {
        let now = now.and_then(|i| self.up(i, |n| n.el.on_files_over.is_some())).map(|i| self.nodes[i].id);
        if now == self.over {
            return;
        }
        for (id, on) in [(std::mem::replace(&mut self.over, now), false), (now, true)] {
            if let Some(f) = id.and_then(|id| self.index(id)).and_then(|i| self.nodes[i].el.on_files_over.clone()) {
                self.send(f(on));
            }
        }
    }

    fn type_text(&mut self, new: &str, typed: bool) {
        if let Some(i) = self.field() {
            self.write(i, new, typed);
        } else if let Some(i) = self.editor() {
            self.write_code(i, new, typed);
        } else if let Some(i) = self.live_typist() {
            self.live_text(i, new);
        } else if let Some(f) = self.typist().and_then(|i| self.nodes[i].el.on_text.clone()).filter(|_| !new.is_empty()) {
            self.send(f(new.to_owned()));
        }
    }

    /// Writes where the caret of a field is.
    fn write(&mut self, i: usize, new: &str, typed: bool) {
        let Kind::Input { value, multiline, .. } = &self.nodes[i].el.kind else { return };
        let clean: String = new.chars().filter(|c| !c.is_control() || (*multiline && matches!(c, '\n' | '\t'))).collect();
        let (value, id) = (value.clone(), self.nodes[i].id);
        if clean.is_empty() || self.nodes[i].el.input.is_none() && self.nodes[i].el.commit.is_none() {
            return;
        }
        let Some(s) = self.states.get_mut(&id) else { return };
        let (value, caret) = s.edit.insert(&value, &clean, typed);
        self.change(i, value, caret);
    }

    fn key(&mut self, key: Key, mods: Mods) {
        if self.key_in_carry(&key, mods.shift) {
            return;
        }
        let turns = matches!(key, Key::Up | Key::Down | Key::PageUp | Key::PageDown);
        if let Some(i) = self.field().filter(|i| turns && self.nodes[*i].el.on_key.is_some()) {
            // They go on from what was typed.
            self.enter(self.nodes[i].id);
            self.refresh();
        }
        if mods == Mods::default() && self.key_in_suggestions(&key) {
            return;
        }
        // The element the keyboard is on, and what it is in, come first.
        let mut at = self.focused.and_then(|id| self.index(id).or_else(|| Some(self.link(id)?.0)));
        while let Some(i) = at {
            if let Some(m) = self.nodes[i].el.on_key.clone().filter(|_| !self.nodes[i].disabled).and_then(|f| f(&key, mods)) {
                return self.send(m);
            }
            at = self.nodes[i].parent;
        }
        if self.key_in_popup(&key, mods) {
            return;
        }
        if self.key_in_web(&key, mods) {
            return;
        }
        if let Some(i) = self.live_typist() {
            // A letter is never a shortcut there: it may be written.
            let writes = matches!(key, Key::Char(_)) && !(mods.ctrl || mods.alt || mods.meta);
            if !writes {
                if self.key_in_menus(&key, mods) {
                    return;
                }
                let m = self.shared.borrow().app.key_in(&self.env.window, &key, mods);
                if let Some(m) = m {
                    return self.send(m);
                }
            }
            return self.live_key(i, key, mods);
        }
        if self.editor().or(self.field()).is_some()
            && Does::PastePlain.keys().and_then(Key::parse).is_some_and(|k| k == (key.clone(), mods))
        {
            return self.do_to_text(Does::PastePlain);
        }
        if let Some(i) = self.editor()
            && self.key_in_code(i, &key, mods)
        {
            return;
        }
        if let Some(i) = self.field() {
            let node = &self.nodes[i];
            let Kind::Input { value, multiline, .. } = &node.el.kind else { return };
            let (value, multiline, id) = (value.clone(), *multiline, node.id);
            if key == Key::Escape && self.states.get_mut(&id).is_some_and(|s| s.draft.take().is_some()) {
                self.dirty = true;
                return;
            }
            if key == Key::Enter {
                self.enter(id);
                match self.nodes[i].el.submit.clone() {
                    Some(m) if !(multiline && mods.shift) => self.emit(i, m),
                    _ if multiline => self.type_text("\n", false),
                    _ => {}
                }
                return;
            }
            if let (Some(page), Some(s)) = (node.page.clone(), self.states.get_mut(&id)) {
                match s.edit.key(&value, &page, multiline, &key, mods) {
                    Outcome::Ignored => {}
                    Outcome::Moved => {
                        self.redraw = true;
                        return;
                    }
                    Outcome::Changed(v, caret) => return self.change(i, v, caret),
                    Outcome::Copy(t) => {
                        if !t.is_empty() {
                            self.effect(Effect::Copy(t));
                        }
                        return;
                    }
                    Outcome::Cut(t, v, caret) => {
                        self.effect(Effect::Copy(t));
                        return self.change(i, v, caret);
                    }
                    Outcome::WantsPaste => {
                        self.effect(Effect::Paste);
                        return;
                    }
                }
            }
        }
        if self.env.menu_bar && mods == Mods::default() && self.key_in_bar(&key) {
            return;
        }
        let on = self.focused.and_then(|id| self.index(id));
        match key {
            Key::Tab if !mods.ctrl && !mods.meta && !mods.alt => {
                let order = self.focus_order();
                if order.is_empty() {
                    return;
                }
                let at = self.focused.and_then(|id| order.iter().position(|o| *o == id));
                let next = match (at, mods.shift) {
                    (None, false) => 0,
                    (None, true) => order.len() - 1,
                    (Some(a), false) => (a + 1) % order.len(),
                    (Some(a), true) => (a + order.len() - 1) % order.len(),
                };
                self.focus_by_key(order[next]);
                return;
            }
            Key::Escape => {
                if self.tip.take().is_some_and(|t| t.shown) {
                    self.dirty = true;
                }
                if let Some(owner) = self.front().and_then(|f| self.nodes[f].popup_of) {
                    return self.close_popup(owner);
                }
                if let Some(m) = self.front().and_then(|f| self.nodes[f].el.dismiss.clone()) {
                    return self.send(m);
                }
                self.selected = None;
            }
            Key::Enter
                if let Some((i, m)) = on
                    .filter(|_| self.field().is_none() && self.editor().is_none())
                    .and_then(|i| Some((i, self.nodes[i].el.submit.clone()?))) =>
            {
                return self.emit(i, m);
            }
            Key::Enter | Key::Char(' ')
                if mods == Mods::default()
                    && on.is_some_and(|i| self.nodes[i].el.carries.is_some() && (key != Key::Enter || !pressable(&self.nodes[i]))) =>
            {
                return self.pick_up_by_key(on.unwrap_or_default());
            }
            Key::Enter | Key::Char(' ') if on.is_some_and(|i| self.field().is_none() && pressable(&self.nodes[i])) => {
                return self.press_with(on.unwrap_or_default(), mods);
            }
            Key::Enter if self.focused.is_some_and(|id| self.link(id).is_some()) => {
                return self.follow_link(self.focused.unwrap_or_default());
            }
            Key::Char('c') if mods.primary() && self.selected.is_some() => {
                let words = self.selected_text();
                if !words.is_empty() {
                    self.effect(Effect::Copy(words));
                }
                return;
            }
            Key::Char('v') if mods.primary() && (self.typist().is_some() || self.paster().is_some()) => {
                return self.effect(Effect::Paste);
            }
            Key::Char('a') if mods.primary() && self.field().is_none() => return self.select_all(self.typist()),
            _ => {}
        }
        if self.key_in_menus(&key, mods) {
            return;
        }
        let m = self.shared.borrow().app.key_in(&self.env.window, &key, mods);
        if let Some(m) = m {
            return self.send(m);
        }
        if self.field().is_none() && self.editor().is_none() {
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

    /// True when the press went on to what is there.
    fn down(&mut self, at: Point, clicks: u8, shift: bool) -> bool {
        self.focus_shown = false;
        self.redraw = true;
        self.tip = None;
        // A menu may be for what is selected.
        if self.hit(at).is_none_or(|i| self.up(i, |n| n.popup_of.is_some()).is_none()) {
            self.selected = None;
        }
        self.link_down = None;
        self.double = None;
        self.put_back();
        if self.inspect {
            self.inspected(at);
            return false;
        }
        if self.press_outside(at) {
            return false;
        }
        self.outside = self.outside_of(at);
        self.tell_points();
        if let Some(id) = self.link_at(at) {
            (self.link_down, self.pressed, self.focused) = (Some(id), None, None);
            return false;
        }
        let hit = self.hit(at);
        self.hover = hit.map(|i| self.nodes[i].id);
        let target = hit.and_then(|i| self.up(i, |n| focusable(n) || pressable(n) || n.el.on_drag.is_some() || n.disabled && pressable(n)));
        // Words in a menu or a card are not the button that opened it.
        let card = hit.and_then(|i| self.up(i, |n| n.popup_of.is_some()));
        let target = target.filter(|i| card.is_none_or(|c| self.up(*i, |n| n.id == self.nodes[c].id).is_some()));
        let target = target.filter(|i| !self.nodes[*i].disabled);
        let typist = target.is_some_and(|i| self.nodes[i].el.on_text.is_some() && self.nodes[i].el.on_drag.is_none());
        self.pressed = target.map(|i| self.nodes[i].id);
        // A button in it is pressed for itself, however often.
        let double =
            hit.filter(|_| clicks == 2).and_then(|i| self.up(i, |n| n.el.double.is_some() || pressable(n) || n.popup_of.is_some()));
        self.double = double.filter(|i| self.nodes[*i].el.double.is_some() && !self.nodes[*i].disabled).map(|i| self.nodes[i].id);
        // The rows of something that has the keyboard for all of them give it that.
        // What a field suggests is pressed without leaving the field.
        let beside = hit.is_some_and(|i| self.up(i, |n| n.el.beside).is_some());
        let to = target
            .and_then(|i| self.up(i, |n| focusable(n) || n.el.focus != Some(false)))
            .map(|i| self.nodes[i].id)
            .filter(|id| self.can_focus(*id));
        if !beside {
            self.focused = to;
        }
        self.drag(at, Phase::Start);
        if let Some(i) = hit.filter(|_| target.is_some_and(|t| self.nodes[t].el.on_drag.is_none() && !takes_text(&self.nodes[t]))) {
            self.press_carrier(i, at);
        }
        // What a terminal shows can be selected, and it has the keyboard too.
        if target.is_none() || typist && hit.is_some_and(|i| self.selectable(i)) {
            self.start_selecting(at, clicks);
        }
        if let Some(i) = target.filter(|i| self.code(*i).is_some()) {
            self.press_code(i, at, clicks, shift);
        }
        if let Some(i) = target
            && let Some(page) = self.nodes[i].page.clone()
        {
            let p = at - self.text_origin(i).to_vec2();
            let (x, y) = (p.x as f32, p.y as f32);
            if let Some(s) = self.states.get_mut(&self.nodes[i].id) {
                s.edit.selection = match clicks {
                    2 => page::Selected::word_at(&page, x, y),
                    3.. => page::Selected::line_at(&page, x, y),
                    _ if shift => s.edit.selection.press_to(&page, x, y),
                    _ => page.at_point(x, y).into(),
                };
            }
        }
        true
    }

    fn moved(&mut self, at: Point) {
        let link = |s: &Self| s.hover.and_then(|id| s.index(id)).and_then(|i| s.link_over(&s.nodes[i]));
        let was = link(self);
        self.pointer = Some(at);
        if self.carry_to(at) {
            return;
        }
        let hover = self.hit(at).map(|i| self.nodes[i].id);
        if hover != self.hover {
            self.hover = hover;
            self.redraw = true;
            self.retarget();
            self.hover_changed();
        }
        // From one link of a text to the next.
        self.redraw |= link(self) != was;
        self.tell_points();
        self.drag(at, Phase::Move);
        self.extend_selection(at);
        // Dragging in a field selects.
        if let Some(i) = self.pressed.and_then(|id| self.index(id)).filter(|i| self.code(*i).is_some()) {
            self.drag_code(i, at);
        }
        if let Some(i) = self.pressed.and_then(|id| self.index(id))
            && let Some(page) = self.nodes[i].page.clone()
        {
            let p = at - self.text_origin(i).to_vec2();
            if let Some(s) = self.states.get_mut(&self.nodes[i].id) {
                s.edit.selection = s.edit.selection.drag_to(&page, p.x as f32, p.y as f32);
                self.redraw = true;
            }
        }
    }

    /// The film of an element, when it can be seen and moves.
    fn runs(&self, i: usize) -> Option<Film> {
        let n = &self.nodes[i];
        let seen = n.clip.intersect(n.rect).area() > 0.0;
        n.el.film.clone().filter(|_| seen && !n.el.paused && !self.env.reduced_motion)
    }

    /// Where a point is in an element, from 0 to 1, from where reading starts.
    fn part(&self, i: usize, at: Point) -> Vec2 {
        let r = self.nodes[i].rect;
        let across = (at.x - r.x0) / r.width().max(1.0);
        Vec2::new(if self.env.right_to_left { 1.0 - across } else { across }, (at.y - r.y0) / r.height().max(1.0))
    }

    /// Tells the element that is pressed how the pointer moves.
    fn drag(&mut self, at: Point, phase: Phase) {
        let Some(i) = self.pressed.and_then(|id| self.index(id)) else { return };
        let Some(f) = self.nodes[i].el.on_drag.clone() else { return };
        let was = self.dragged.replace(at).unwrap_or(at);
        let by = if phase == Phase::Start { Vec2::ZERO } else { at - was };
        if phase == Phase::End {
            self.dragged = None;
        } else if phase == Phase::Move && by == Vec2::ZERO {
            return;
        }
        let part = self.part(i, at);
        let m = f(Drag { phase, at, by, part });
        self.send(m);
    }

    /// Where a node's text starts. A one-line field has it in its middle, and slides so that its caret can be seen.
    pub(crate) fn text_origin(&self, i: usize) -> Point {
        let n = &self.nodes[i];
        let r = inner(n);
        let mut o = r.origin();
        let field = matches!(n.el.kind, Kind::Input { multiline: false, .. });
        let (wide, tall) = match (&n.shown, &n.page) {
            (Some(l), _) => (l.full_width(), l.height()),
            (_, Some(p)) if field => (p.full_width(), p.height()),
            _ => return o,
        };
        if self.env.right_to_left && (field || (n.el.look.cut.is_some() || n.el.look.no_wrap) && !n.el.look.cells) {
            // One line knows nothing of the room beside it.
            o.x += (r.width() - f64::from(wide)).max(0.0);
        }
        if !field {
            return o;
        }
        o.y += ((r.height() - f64::from(tall)) / 2.0).max(0.0);
        if let (Some(s), Some(page)) = (self.states.get(&n.id).filter(|_| self.focused == Some(n.id)), &n.page) {
            let x = page.caret(s.edit.selection.focus, 1.0).x1;
            o.x -= (x - r.width() + 1.0).max(0.0);
        }
        o
    }

    pub(crate) fn paint_node(&self, i: usize, moved: Vec2, c: &mut Drawing, mode: PaintMode, front: &mut Vec<(usize, Vec2)>) {
        self.paint_lit(i, moved, c, mode, front, None);
    }

    /// `lit` is the colour the pointer gives the text of what it is in.
    fn paint_lit(&self, i: usize, moved: Vec2, c: &mut Drawing, mode: PaintMode, front: &mut Vec<(usize, Vec2)>, lit: Option<Color>) {
        if self.away(i) {
            return;
        }
        let n = &self.nodes[i];
        let lit = self.lit(n, lit);
        let color = lit.unwrap_or(n.color);
        let motion = self.states.get(&n.id).and_then(|s| s.motion.as_ref()).filter(|_| n.el.motion.is_some());
        let moved = moved + motion.map_or(Vec2::ZERO, |m| Vec2::new(m.x.x, m.y.x));
        let rect = n.rect + moved;
        let seen = (n.clip + moved).intersect(rect);
        let look = &n.el.look;
        let radii = look.radii(self.env.right_to_left);
        let cuts = n.el.scroll || n.el.scroll_x || n.el.clip;
        // Children may stick out of a box, so it is only skipped when it cuts them off.
        if cuts && seen.area() <= 0.0 {
            return;
        }
        let opacity =
            look.opacity * motion.map_or(1.0, |m| (1.0 + m.opacity.x) as f32).clamp(0.0, 1.0) * if n.el.disabled { 0.5 } else { 1.0 };
        let opacity = if self.carry.as_ref().is_some_and(|c| c.held && c.id == n.id) { opacity * 0.35 } else { opacity };
        let opacity = match n.el.pulse.filter(|_| !self.env.reduced_motion) {
            Some((each, late)) => opacity * (0.65 + 0.35 * ((self.now + late) / each * std::f64::consts::TAU).cos() as f32),
            None => opacity,
        };
        if opacity <= 0.0 {
            return;
        }
        let pushed = c.len();
        let scale = motion.map_or(1.0, |m| 1.0 + m.scale.x);
        let mut open = 0;
        if (scale - 1.0).abs() > 1e-4 {
            c.push(Op::PushMove(about(rect.center(), scale)));
            open += 1;
        }
        // Glass has to see what is behind it, so it is drawn before its element fades, and blurs less while that fades.
        if let Some(blur) = look.glass {
            c.push(Op::Glass { rect, radius: radii, blur: blur * f64::from(opacity) });
        }
        if opacity < 1.0 {
            c.push(Op::PushOpacity(opacity));
            open += 1;
        }
        let empty = c.len();
        if let Some((down, blur, color)) = look.shadow {
            c.push(Op::Shadow { rect: rect + Vec2::new(0.0, down), radius: radii, blur, color });
        }
        let fill = match motion {
            Some(m) => {
                let k = |i: usize| (m.fill[i] + m.colors[i].x as f32).clamp(0.0, 1.0);
                Some(Color::new([k(0), k(1), k(2), k(3)])).filter(|c| c.components[3] > 0.0)
            }
            None => self.fill_of(n),
        };
        if look.desktop_fill.is_some() && self.env.desktop {
            c.push(Op::Desktop { rect, radius: radii });
        }
        if let Some(f) = fill {
            fill_with(c, rect, radii, f);
        }
        if let Some(paint) = &look.paint {
            c.push(Op::Fill { rect, radius: radii, paint: paint.clone() });
        }
        let near = look.focus_border.filter(|_| self.focus_within(n.id));
        if let Some((w, color)) = near.map(|c| (look.border.map_or(1.0, |b| b.0), c)).or(look.border) {
            c.push(Op::Stroke { rect, radius: radii, width: f64::from(w), color, dash: look.dash });
        }
        for (side, w, color) in &look.edges {
            let w = f64::from(*w);
            let start = (*side == Side::Before) != self.env.right_to_left;
            let line = match side {
                Side::Above => Rect { y1: rect.y0 + w, ..rect },
                Side::Below => Rect { y0: rect.y1 - w, ..rect },
                Side::Before | Side::After if start => Rect { x1: rect.x0 + w, ..rect },
                Side::Before | Side::After => Rect { x0: rect.x1 - w, ..rect },
            };
            fill_with(c, line, 0.0, *color);
        }
        let theme = &self.env.theme;
        let covered = n.secret && mode == PaintMode::Shared;
        match &n.el.kind {
            Kind::Image { .. } if covered => fill_with(c, inner(n) + moved, radii, theme.muted),
            Kind::Image { image, fit } => {
                let image = match (&n.el.film, self.states.get(&n.id)) {
                    (Some(f), Some(s)) => f.at(s.film),
                    _ => self.video_now(n.id).unwrap_or(image),
                };
                let room = inner(n) + moved;
                let (w, h) = (f64::from(image.width()), f64::from(image.height()));
                let by = (room.width() / w, room.height() / h);
                let by = if *fit == Fit::Contain { by.0.min(by.1) } else { by.0.max(by.1) };
                let to = Rect::from_center_size(room.center(), (w * by, h * by));
                let cut = *fit == Fit::Cover && (to.width() > room.width() + 0.5 || to.height() > room.height() + 0.5);
                if cut {
                    c.push(Op::PushClip { rect: room, radius: radii });
                }
                c.push(Op::Image { image: image.clone(), rect: to, radius: if cut { 0.0.into() } else { radii } });
                if cut {
                    c.push(Op::Pop);
                }
            }
            Kind::Canvas(_) if covered => fill_with(c, inner(n) + moved, radii, theme.muted),
            Kind::Canvas(draw) => {
                let room = inner(n) + moved;
                c.push(Op::PushClip { rect: room, radius: 0.0.into() });
                draw(&mut Pen {
                    out: c,
                    text: &mut self.shared.borrow_mut().text,
                    size: room.size(),
                    theme: *theme,
                    color,
                    text_scale: self.env.text_scale,
                    right_to_left: self.env.right_to_left,
                    now: self.now,
                    at: room.origin().to_vec2(),
                    weight: 400.0,
                });
                c.push(Op::Pop);
            }
            Kind::Live(_) if covered => fill_with(c, inner(n) + moved, radii, theme.muted),
            Kind::Live(live) => {
                if let Some(image) = live.picture() {
                    let room = inner(n) + moved;
                    let to = crate::live::place(&image, room, self.env.scale);
                    let fits = (to.x1 - room.x1).abs() < 1.0 && (to.y1 - room.y1).abs() < 1.0;
                    if !fits {
                        c.push(Op::PushClip { rect: room, radius: radii });
                    }
                    c.push(Op::Image { image, rect: to, radius: if fits { radii } else { 0.0.into() } });
                    if !fits {
                        c.push(Op::Pop);
                    }
                }
            }
            // What a window shows instead of the page while something is in front of it, and what is in pictures.
            Kind::Web(_) => {
                let (room, address) = (inner(n) + moved, self.web_address(i).unwrap_or_default());
                c.push(Op::PushClip { rect: room, radius: radii });
                fill_with(c, room, 0.0, theme.surface);
                let mut pen = Pen {
                    out: c,
                    text: &mut self.shared.borrow_mut().text,
                    size: room.size(),
                    theme: *theme,
                    color,
                    text_scale: self.env.text_scale,
                    right_to_left: self.env.right_to_left,
                    now: self.now,
                    at: room.origin().to_vec2(),
                    weight: 400.0,
                };
                pen.words(Point::new(room.width() / 2.0, room.height() / 2.0), crate::Align::Center, 13.0, theme.muted, &address);
                c.push(Op::Pop);
            }
            Kind::Icon { path, view, line } => {
                let room = inner(n) + moved;
                let to = Affine::translate(room.origin().to_vec2()) * Affine::scale(room.width() / view);
                c.push(Op::Path { path: path.clone(), to, width: *line, color });
            }
            _ => {}
        }
        let hides = covered && !self.shows_placeholder(n);
        if hides && (n.shown.is_some() || n.page.is_some()) {
            fill_with(c, inner(n) + moved, 3.0, theme.muted);
        }
        if let Some(layout) = n.shown.as_ref().filter(|_| !hides) {
            let origin = self.text_origin(i) + moved;
            for (b, _) in self.selection_in(i).map(|s| s.geometry(layout)).unwrap_or_default() {
                fill_with(c, Rect::new(b.x0, b.y0, b.x1, b.y1) + origin.to_vec2(), 2.0, theme.selection);
            }
            let layout = lit.map_or_else(|| layout.clone(), |c| self.text_in(n, c));
            let words = Words { layout, light: None, link: self.link_over(n), at: origin };
            let words = match n.el.shimmer.filter(|_| !self.env.reduced_motion) {
                Some((light, each)) => words.lit(light, (self.now / each).rem_euclid(1.0)),
                None => words,
            };
            let drawings = if let Kind::Text(spans) = &n.el.kind
                && spans.iter().any(|s| s.drawn.is_some())
            {
                words.drawings().into_iter().filter_map(|(k, r)| Some((spans.get(k)?, r))).collect()
            } else {
                Vec::new()
            };
            words.paint(c);
            let by = f64::from(self.env.text_scale);
            for (s, room) in drawings {
                let Some(d) = s.in_line() else { continue };
                c.push(Op::PushMove(Affine::translate(room.origin().to_vec2()) * Affine::scale(by)));
                (d.draw)(&mut Pen {
                    out: c,
                    text: &mut self.shared.borrow_mut().text,
                    size: d.size,
                    theme: *theme,
                    color: s.color.or(s.link.as_ref().map(|_| theme.accent)).unwrap_or(color),
                    text_scale: 1.0,
                    right_to_left: self.env.right_to_left,
                    now: self.now,
                    at: Vec2::ZERO,
                    weight: 400.0,
                });
                c.push(Op::Pop);
            }
        }
        if let Some(page) = &n.page {
            let origin = self.text_origin(i) + moved;
            c.push(Op::PushClip { rect: inner(n) + moved, radius: 0.0.into() });
            let edit = self.states.get(&n.id).map(|s| &s.edit).filter(|_| self.focused == Some(n.id));
            // Only the paragraphs in sight.
            let sight = (seen.y0 - origin.y - 100.0) as f32..(seen.y1 - origin.y + 100.0) as f32;
            if !hides {
                for b in edit.map(|e| e.selection.boxes(page, sight.clone())).unwrap_or_default() {
                    fill_with(c, b + origin.to_vec2(), 2.0, theme.selection);
                }
                let page = match lit {
                    Some(c) if !self.shows_placeholder(n) => &self.page_in(n, c),
                    _ => page,
                };
                for (layout, at) in page.between(sight) {
                    Words { layout: layout.clone(), light: None, link: None, at: origin + at.to_vec2() }.paint(c);
                }
            }
            if let Some(e) = edit {
                let at = if self.shows_placeholder(n) { Place::at(0) } else { e.selection.focus };
                fill_with(c, page.caret(at, 1.5) + origin.to_vec2(), 0.0, theme.accent);
            }
            c.push(Op::Pop);
        }
        if cuts {
            c.push(Op::PushClip { rect, radius: radii });
        }
        if matches!(n.el.kind, Kind::Code { .. }) {
            self.paint_code(i, moved, c, mode);
        }
        let stays = |k: &&usize| self.nodes[**k].el.stays;
        for k in n.children.iter().filter(|k| !stays(k)).chain(n.children.iter().filter(stays)) {
            if self.nodes[*k].layer {
                front.push((*k, moved));
                continue;
            }
            // Rows and paragraphs out of sight cost nothing.
            let k_rect = self.nodes[*k].rect + moved;
            let near = rect.inflate(200.0, 200.0);
            if n.el.scroll && k_rect.intersect(near).area() <= 0.0 && k_rect.area() > 0.0 {
                continue;
            }
            self.paint_lit(*k, moved, c, mode, front, lit);
        }
        let seen = |across| Some(self.scroll_bar(n.id, across)).filter(|seen| look.bar && *seen > 0.0);
        let bar = |seen: f32| theme.muted.with_alpha(0.3 * seen);
        if let Some(((y, most), seen)) = self.scroll_of(i).filter(|(_, most)| *most > 0.0).zip(seen(false)) {
            let tall = rect.height();
            let thumb = (tall * tall / n.content).max(28.0).min(tall);
            let top = rect.y0 + (tall - thumb) * (y / most);
            fill_with(c, Rect::new(rect.x1 - 7.0, top + 2.0, rect.x1 - 3.0, top + thumb - 2.0), 2.0, bar(seen));
        }
        // It would lie over the names of tabs.
        let clear = n.el.role != Some(Role::TabList) || self.hover_within(n.id);
        if let Some(((x, most), seen)) = self.scroll_x_of(i).filter(|(_, most)| clear && *most > 0.0).zip(seen(true)) {
            let wide = rect.width();
            let thumb = (wide * wide / n.wide).max(28.0).min(wide);
            let left = rect.x0 + (wide - thumb) * (x / most);
            fill_with(c, Rect::new(left + 2.0, rect.y1 - 6.0, left + thumb - 2.0, rect.y1 - 3.0), 1.5, bar(seen));
        }
        if cuts {
            c.push(Op::Pop);
        }
        if self.focus_shown {
            let ring = |c: &mut Drawing, r: Rect, radius: RoundedRectRadii| {
                c.push(Op::Stroke { rect: r, radius, width: 2.0, color: theme.accent, dash: None })
            };
            // Tabs have the keyboard as one, and show which of them is on.
            let tabs = self.focused == Some(n.id) && n.el.role == Some(Role::TabList);
            if let Some(on) = if tabs { self.active_in(i) } else { None } {
                let on = &self.nodes[on];
                ring(c, on.rect + moved, on.el.look.radii(self.env.right_to_left));
            } else if self.focused == Some(n.id) {
                ring(c, rect.inflate(3.0, 3.0), grown(radii, 3.0));
            }
            for r in n.links.iter().filter(|l| self.focused == Some(l.id)).flat_map(|l| &l.boxes) {
                ring(c, (*r + moved).inflate(2.0, 1.0), 3.0.into());
            }
        }
        if c.len() == empty && look.glass.is_none() {
            c.truncate(pushed);
            return;
        }
        c.extend(std::iter::repeat_n(Op::Pop, open));
    }

    fn paint_ghost(&self, g: &Ghost, mode: PaintMode, c: &mut Drawing) {
        let gone = 1.0 - g.left.x;
        let opacity = (1.0 + (g.to.opacity - 1.0) * gone).clamp(0.0, 1.0) as f32;
        let scale = 1.0 + (g.to.scale - 1.0) * gone;
        c.push(Op::PushMove(Affine::translate(g.to.from * gone) * about(g.middle, scale)));
        c.push(Op::PushOpacity(opacity));
        c.extend_from_slice(if mode == PaintMode::Shared { &g.shared } else { &g.screen });
        c.extend([Op::Pop, Op::Pop]);
    }

    /// The box, name and source of what is under the pointer.
    fn paint_inspector(&mut self, c: &mut Drawing) {
        let Some(i) = self.pointer.and_then(|p| self.hit(p)) else { return };
        let (rect, info) = (self.nodes[i].rect, self.info(i));
        let mark = Color::from_rgba8(230, 60, 160, 255);
        fill_with(c, rect, 0.0, mark.with_alpha(0.12));
        c.push(Op::Stroke { rect, radius: 0.0.into(), width: 1.0, color: mark, dash: None });
        let words = vec![Span::new(format!("{info}\n{}", info.source))];
        let look = crate::el::text::<()>("").font_size(12.0).look.clone();
        let ask = Ask { spans: Cow::Owned(words), look: &look, color: Color::WHITE, scale: 1.0, link: Color::WHITE, right: false };
        let layout = self.shared.borrow_mut().text.layout(&ask, Some((self.env.size.width as f32 - 40.0).clamp(80.0, 520.0)));
        let size = Size::new(f64::from(layout.width()) + 16.0, f64::from(layout.height()) + 12.0);
        let below = rect.y1 + 6.0 + size.height <= self.env.size.height;
        let y = if below { rect.y1 + 6.0 } else { (rect.y0 - 6.0 - size.height).max(4.0) };
        let x = rect.x0.min(self.env.size.width - size.width - 4.0).max(4.0);
        let label = Rect::from_origin_size((x, y), size);
        fill_with(c, label, 6.0, Color::from_rgba8(25, 20, 30, 245));
        c.push(Op::Words(Words { layout, light: None, link: None, at: label.origin() + Vec2::new(8.0, 6.0) }));
    }

    /// A press while inspecting copies where the element was made.
    fn inspected(&mut self, at: Point) {
        if let Some(i) = self.hit(at) {
            self.effect(Effect::Copy(self.nodes[i].el.source.to_string()));
        }
    }

    fn shows_placeholder(&self, n: &Node<A::Msg>) -> bool {
        matches!(&n.el.kind, Kind::Input { value, .. } if value.is_empty()) && n.composing.is_none()
    }
}

pub(crate) fn fill_with(c: &mut Drawing, rect: Rect, radius: impl Into<RoundedRectRadii>, color: Color) {
    c.push(Op::Fill { rect, radius: radius.into(), paint: Paint::Solid(color) });
}

/// The menu bar of an app where the system has no menu with the app's name.
fn all_menus<A: App>(app: &A, window: &str) -> Vec<Menu<A::Msg>> {
    let AppMenu { title, items, .. } = app.app_menu();
    let own = (!items.is_empty()).then_some(Menu { title, items });
    own.into_iter().chain(app.menus_in(window)).collect()
}

/// Larger or smaller, around a point that stays where it is.
fn about(middle: Point, scale: f64) -> Affine {
    Affine::translate(middle.to_vec2()) * Affine::scale(scale) * Affine::translate(-middle.to_vec2())
}

/// Padding and border above and below what is in it.
fn pad(s: &taffy::Style) -> f64 {
    let of = |v: taffy::LengthPercentage| f64::from(v.into_raw().value());
    of(s.padding.top) + of(s.padding.bottom) + of(s.border.top) + of(s.border.bottom)
}

impl<M> Node<M> {
    /// Takes the keyboard for itself: a dialog or an open popup.
    pub(crate) fn is_front(&self) -> bool {
        self.el.dismiss.is_some() || self.popup_of.is_some()
    }
}

/// A press on it does something.
pub(crate) fn pressable<M>(n: &Node<M>) -> bool {
    n.el.press.is_some() || n.el.press_with.is_some() || n.el.act.is_some() || n.el.popup.as_ref().is_some_and(|p| !p.context)
}

pub(crate) fn focusable<M>(n: &Node<M>) -> bool {
    !n.disabled
        && n.el.focus.unwrap_or_else(|| {
            pressable(n) || n.el.carries.is_some() || takes_text(n) || n.el.on_set.is_some() || matches!(n.el.kind, Kind::Web(_))
        })
}

pub(crate) fn takes_text<M>(n: &Node<M>) -> bool {
    matches!(n.el.kind, Kind::Input { .. } | Kind::Code { .. } | Kind::Live(_)) || n.el.on_text.is_some()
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

pub(crate) fn ask<'a, M>(n: &'a Node<M>, env: &Env) -> Ask<'a> {
    let (spans, color) = match &n.el.kind {
        Kind::Input { value, .. } if let Some((r, new)) = &n.composing => {
            let spans = vec![Span::new(&value[..r.start]), Span::new(new).underline(), Span::new(&value[r.end..])];
            (Cow::Owned(spans), n.color)
        }
        Kind::Text(s) => (Cow::Borrowed(s.as_slice()), n.color),
        Kind::Input { value, placeholder, .. } if value.is_empty() => {
            (Cow::Owned(vec![Span::new(placeholder)]), n.el.look.hint.unwrap_or(env.theme.muted))
        }
        Kind::Input { value, .. } if n.el.secret => (Cow::Owned(vec![Span::new(DOT.repeat(value.chars().count()))]), n.color),
        Kind::Input { value, .. } => {
            let parts = n.el.parts.as_ref().map(|f| f(value));
            let whole = |p: &Vec<Span>| p.iter().flat_map(|s| s.text.bytes()).eq(value.bytes());
            let parts = parts.filter(whole).unwrap_or_else(|| vec![Span::new(value)]);
            (Cow::Owned(if n.wrong.is_empty() { parts } else { marked(parts, &n.wrong, env.theme.danger) }), n.color)
        }
        _ => (Cow::Borrowed(&[][..]), n.color),
    };
    Ask { spans, look: &n.el.look, color, scale: env.text_scale, link: env.theme.accent, right: env.right_to_left && !n.el.look.cells }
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
        self.plain = env.zoomed(1.0);
        let new = Self::fitted(&self.shared.borrow().app, &self.plain);
        let mut env = if env.zoom == new.zoom { Env { title_room: new.title_room, ..env } } else { new };
        env.theme = self.shared.borrow().app.theme(env.dark);
        Self::settle_language(&self.shared.borrow().app, &mut env);
        if env != self.env {
            self.env = env;
            self.jump = true;
            self.dirty = true;
            self.changed = true;
        }
    }

    fn handle(&mut self, input: Input) {
        self.refresh();
        if !self.env.menu_bar {
            return self.take_input(input);
        }
        let (was, inside, open) = (self.focused, self.in_bar(), self.bar_open());
        let elsewhere = match &input {
            Input::Down { at, .. } => at.y > f64::from(crate::ui::BAR),
            Input::Key { key, .. } => *key == Key::Escape,
            _ => false,
        };
        self.take_input(input);
        self.refresh();
        // An open menu without a choice in it that has the keyboard is still the bar.
        if !inside && !open && self.in_bar() {
            self.before_bar = was;
        }
        // Once something was chosen the keyboard is back where it was, and a bar that waits goes.
        if open && !self.bar_open() {
            self.leave_bar();
        }
        if self.bar_shown && !self.bar_open() && (open || elsewhere) {
            self.show_bar(false);
        }
    }

    fn tick(&mut self, now: f64) {
        self.refresh();
        let dt = (now - self.now).max(0.0);
        self.now = self.now.max(now);
        for n in self.moving.iter().map(|i| &self.nodes[*i]) {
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
        self.seek_videos();
        self.play_videos(dt);
        self.look_at_lives();
        for i in self.moving.clone() {
            let Some(f) = self.runs(i) else { continue };
            let Some(s) = self.states.get_mut(&self.nodes[i].id) else { continue };
            let before = f.nth(s.film);
            s.film = (s.film + dt) % f.seconds().max(0.001);
            self.redraw |= f.nth(s.film) != before;
        }
        for g in &mut self.ghosts {
            g.left.step(g.spring, dt);
            self.redraw = true;
        }
        self.ghosts.retain(|g| !g.left.settled(0.005));
        self.show_tip();
        self.hide_scroll_bars();
        self.glide(dt);
        self.scroll_while_selecting(dt);
        self.scroll_while_carrying(dt);
        loop {
            let next = {
                let mut s = self.shared.borrow_mut();
                let due =
                    (0..s.timers.len()).filter(|i| s.timers[*i].at <= self.now).min_by(|a, b| s.timers[*a].at.total_cmp(&s.timers[*b].at));
                due.map(|i| match s.timers[i].every {
                    Some(every) => {
                        let t = &mut s.timers[i];
                        t.at += every * ((self.now - t.at) / every).floor().max(0.0) + every;
                        t.m.clone()
                    }
                    None => s.timers.remove(i).m,
                })
            };
            let Some(m) = next else { break };
            self.send_from(None, m);
        }
    }

    fn now(&self) -> f64 {
        self.now
    }

    fn poll(&mut self) -> bool {
        let mut any = false;
        loop {
            let next = self.shared.borrow().rx.try_recv();
            let Ok((from, m)) = next else { break };
            if from.is_some_and(|stop| stop.load(Ordering::SeqCst)) {
                continue;
            }
            self.send_from(None, m);
            any = true;
        }
        any
    }

    fn tasks(&self) -> usize {
        self.shared.borrow().tasks.load(Ordering::SeqCst)
    }

    fn next_timer(&self) -> Option<f64> {
        let s = self.shared.borrow();
        let films = self.moving.iter().copied().filter_map(|i| {
            let next = self.runs(i)?.next(self.states.get(&self.nodes[i].id)?.film)?;
            // A little late, so that the frame has changed by then.
            Some(self.now + next + 0.001)
        });
        s.timers
            .iter()
            .map(|t| t.at)
            .chain(films)
            .chain(self.video_due())
            .chain(self.tip.as_ref().and_then(Tip::due))
            .chain(self.spelling_due())
            .chain(self.scroll_bar_due())
            .min_by(f64::total_cmp)
    }

    fn animating(&mut self) -> bool {
        self.refresh();
        !self.ghosts.is_empty()
            || !self.glides.is_empty()
            || self.scroll_bars_going()
            || self.selecting_past_edge()
            || self.carrying_past_edge()
            || self.code_past_edge().is_some()
            || self.states.values_mut().filter_map(|s| s.motion.as_mut()).any(|m| m.parts().any(|(o, _)| *o != Offset::default()))
    }

    fn take_redraw(&mut self) -> bool {
        self.refresh();
        std::mem::take(&mut self.redraw)
    }

    fn paint(&mut self, mode: PaintMode) -> Drawing {
        self.refresh();
        let mut c = Vec::new();
        fill_with(&mut c, Rect::from_origin_size(Point::ZERO, self.env.size), 0.0, self.env.theme.background);
        let mut front = vec![(0, Vec2::ZERO)];
        let mut at = 0;
        while let Some((i, moved)) = front.get(at).copied() {
            self.paint_node(i, moved, &mut c, mode, &mut front);
            at += 1;
        }
        for g in &self.ghosts {
            self.paint_ghost(g, mode, &mut c);
        }
        self.paint_carried(mode, &mut c);
        if self.inspect {
            self.paint_inspector(&mut c);
        }
        c
    }

    fn nodes(&mut self) -> Vec<NodeInfo> {
        self.refresh();
        (0..self.nodes.len()).flat_map(|i| std::iter::once(self.info(i)).chain(self.link_infos(i))).collect()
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
        let Some(i) = self.index(id) else {
            match r.action {
                Action::Click => self.follow_link(id),
                Action::Focus => Drive::focus(self, id),
                _ => {}
            }
            return;
        };
        match (r.action, r.data) {
            (Action::SetValue, Some(ActionData::NumericValue(v))) if !self.nodes[i].disabled => self.set_number(i, v),
            (Action::Increment | Action::Decrement, _) if !self.nodes[i].disabled => {
                let by = if r.action == Action::Increment { 0.05 } else { -0.05 };
                if let Some(range) = self.nodes[i].el.range {
                    self.set_number(i, range.value + self.nodes[i].el.step.map_or((range.max - range.min) * by, |s| s * by.signum()));
                }
            }
            (Action::Click, _) if self.carry.as_ref().is_some_and(|c| c.held && c.id != id) && self.nodes[i].el.takes.is_some() => {
                self.let_go_on(i);
            }
            (Action::Click, _) if self.nodes[i].el.carries.is_some() && !pressable(&self.nodes[i]) => {
                self.put_back();
                self.pick_up_by_key(i);
            }
            (Action::Click, _) => self.press(i),
            (Action::Focus, _) => Drive::focus(self, id),
            (Action::ScrollIntoView, _) => self.reveal(id),
            (Action::SetValue, Some(ActionData::Value(v))) if self.code(i).is_some() && !self.nodes[i].disabled => {
                if let Some(s) = self.states.get_mut(&id) {
                    (s.code.anchor, s.code.caret) = (0, s.code.text.len());
                }
                self.write_code(i, &v, false);
            }
            (Action::SetValue, Some(ActionData::Value(v))) if !self.nodes[i].disabled => {
                let end = v.len();
                self.change(i, v.into(), end);
                self.enter(id);
            }
            (Action::SetTextSelection, Some(ActionData::SetTextSelection(t))) if !self.nodes[i].disabled => {
                if let (Some(a), Some(b)) = (self.text_place(i, t.anchor), self.text_place(i, t.focus)) {
                    let (Some(page), Some(s)) = (self.nodes[i].page.clone(), self.states.get_mut(&id)) else { return };
                    let at = |b| page.fit(Place::at(b));
                    s.edit.selection = page::Selected::new(at(a), at(b));
                    self.redraw = true;
                }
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
        if self.can_focus(id) {
            self.focused = Some(id);
            self.redraw = true;
            self.reveal(id);
        }
    }

    fn under(&mut self, at: Point) -> Vec<u64> {
        self.refresh();
        let mut out: Vec<u64> = self.link_at(at).into_iter().collect();
        let mut next = self.hit(at);
        while let Some(i) = next {
            out.push(self.nodes[i].id);
            next = self.nodes[i].parent;
        }
        out
    }

    fn reveal(&mut self, id: u64) {
        self.refresh();
        self.reveal_node(id, Reveal::default());
    }

    fn caret(&mut self) -> Option<Rect> {
        self.refresh();
        if let Some(i) = self.typist() {
            let r = inner(&self.nodes[i]);
            return Some(Rect::from_origin_size(r.origin(), (1.5, r.height().min(20.0))));
        }
        if let Some(i) = self.editor() {
            return self.code_caret(i);
        }
        if let Some(i) = self.live_typist() {
            return self.live_caret(i);
        }
        let i = self.field()?;
        let n = &self.nodes[i];
        let b = n.page.as_ref()?.caret(self.states.get(&n.id)?.edit.selection.focus, 1.5);
        Some(b + self.text_origin(i).to_vec2())
    }

    fn takes_keys(&mut self) -> bool {
        self.refresh();
        self.live_typist().is_some()
    }

    fn shows_live(&mut self) -> bool {
        self.refresh();
        self.any_live()
    }

    fn set_waker(&mut self, wake: Box<dyn Fn() + Send>) {
        *self.shared.borrow().proxy.waker.lock().unwrap_or_else(|e| e.into_inner()) = Some(wake);
    }

    fn take_copied(&mut self) -> Option<String> {
        self.take_effects(|e| if let Effect::Copy(t) = e { Ok(t) } else { Err(e) }).pop()
    }

    fn take_copied_image(&mut self) -> Option<crate::Image> {
        self.take_effects(|e| if let Effect::CopyImage(i) = e { Ok(i) } else { Err(e) }).pop()
    }
    fn take_paste_request(&mut self) -> bool {
        let asked = self.take_effects(|e| match e {
            Effect::Paste => Ok(false),
            Effect::PastePlain => Ok(true),
            e => Err(e),
        });
        self.plain_paste = asked.last() == Some(&true);
        !asked.is_empty()
    }

    fn takes_things(&mut self) -> bool {
        self.refresh();
        !std::mem::take(&mut self.plain_paste) && self.paster().is_some()
    }

    fn set_spelling(&mut self, on: bool) {
        self.turn_spelling(on);
    }
    fn take_spelling(&mut self) -> Vec<SpellAsk> {
        self.asked_spelling()
    }
    fn learn_spelling(&mut self, ask: SpellAsk, answer: Vec<String>) {
        self.told_spelling(ask, answer);
    }

    fn web_views(&mut self) -> Vec<crate::WebView> {
        self.webs()
    }
    fn take_web(&mut self) -> Vec<(u64, crate::WebDo)> {
        self.web_orders()
    }
    fn web_told(&mut self, id: u64, event: crate::WebEvent) {
        self.web_event(id, event);
    }
    fn take_sounds(&mut self) -> Vec<crate::SoundDo> {
        self.sound_orders()
    }
    fn sound_told(&mut self, id: u64, told: crate::SoundTold) {
        self.sound_event(id, told);
    }
    fn be_patient(&mut self, yes: bool) {
        self.patient = yes;
    }
    fn sounds(&self) -> Vec<crate::SoundNow> {
        self.sounds_now()
    }
    fn take_locates(&mut self) -> Vec<u64> {
        self.locate_orders()
    }
    fn located(&mut self, id: u64, place: crate::Located) {
        self.located_at(id, place);
    }
    fn locating(&self) -> Vec<(u64, String)> {
        self.who_locates()
    }

    fn take_opened(&mut self) -> Vec<String> {
        self.take_effects(|e| if let Effect::Open(u) = e { Ok(u) } else { Err(e) })
    }

    fn notice_pressed(&mut self, number: u64) {
        // One that was pressed may still be there, and be pressed again.
        let pressed = self.shared.borrow().notices.iter().find(|n| n.0 == number).map(|n| n.1.clone());
        if let Some(m) = pressed {
            self.send_from(None, m);
        }
    }
    fn take_notices(&mut self) -> Vec<Notice> {
        self.take_effects(|e| if let Effect::Notify(n) = e { Ok(n) } else { Err(e) })
    }

    fn quitting(&self) -> bool {
        self.shared.borrow().effects.contains(&Effect::Quit)
    }

    fn pointer(&mut self) -> Pointer {
        self.refresh();
        if self.carry.as_ref().is_some_and(|c| c.held) {
            return Pointer::Grabbing;
        }
        let Some(at) = self.pointer else { return Pointer::Arrow };
        if self.link_at(at).is_some() {
            return Pointer::Hand;
        }
        let from = self.pressed.and_then(|id| self.index(id)).or_else(|| self.hit(at));
        let Some(i) = from else { return Pointer::Arrow };
        if self.up(i, |n| n.disabled).is_some() {
            return Pointer::Arrow;
        }
        match self.up(i, |n| n.el.pointer.is_some()) {
            Some(k) => self.nodes[k].el.pointer.unwrap_or_default(),
            None if let Some(p) = self.live_pointer(i) => p,
            None if matches!(self.nodes[i].el.kind, Kind::Input { .. } | Kind::Code { .. }) || self.selectable(i) => Pointer::Text,
            None => Pointer::Arrow,
        }
    }

    fn asked_files(&self) -> Option<FileAsk> {
        self.shared.borrow().asks.front().map(|a| a.0.clone())
    }

    fn answer_files(&mut self, files: Vec<PathBuf>) {
        let asked = self.shared.borrow_mut().asks.pop_front();
        if let Some((_, then)) = asked {
            self.send_from(None, then(files));
        }
    }

    fn menus(&self) -> Vec<Menu<usize>> {
        crate::menu::numbered(all_menus(&self.shared.borrow().app, &self.env.window)).0
    }

    fn app_menu(&self) -> AppMenu<usize> {
        let AppMenu { title, items, version, about, services, hide, hide_others, show_all, quit } = self.shared.borrow().app.app_menu();
        let items = crate::menu::numbered(vec![Menu { title: String::new(), items }]).0.remove(0).items;
        AppMenu { title, items, version, about, services, hide, hide_others, show_all, quit }
    }

    fn badge(&self) -> Option<String> {
        self.shared.borrow().app.badge()
    }

    fn take_shown(&mut self, window: &str) -> Option<bool> {
        self.take_effects(|e| if let Effect::Show(key, yes) = &e { if key == window { Ok(*yes) } else { Err(e) } } else { Err(e) }).pop()
    }

    fn take_said(&mut self) -> Vec<Option<String>> {
        self.take_effects(|e| if let Effect::Say(s) = e { Ok(s) } else { Err(e) })
    }

    fn take_looked_up(&mut self) -> Vec<String> {
        self.take_effects(|e| if let Effect::LookUp(s) = e { Ok(s) } else { Err(e) })
    }

    fn take_does(&mut self) -> Vec<Does> {
        self.take_effects(|e| if let Effect::System(d) = e { Ok(d) } else { Err(e) })
    }

    fn choose(&mut self, item: usize) -> Option<Input> {
        let chosen = crate::menu::numbered(all_menus(&self.shared.borrow().app, &self.env.window)).1.into_iter().nth(item);
        self.chosen(chosen?)
    }

    fn tray(&self) -> Option<Tray<usize>> {
        let t = self.shared.borrow().app.tray()?;
        Some(Tray { icon: t.icon, tooltip: t.tooltip, shape: t.shape, menu: crate::menu::numbered(vec![t.menu]).0.pop()? })
    }

    fn choose_tray(&mut self, item: usize) {
        let menu = self.shared.borrow().app.tray().map(|t| t.menu);
        match crate::menu::numbered(menu.into_iter().collect()).1.into_iter().nth(item) {
            Some((Chosen::Message(m), true, _)) => self.send_from(None, m),
            Some(c) => {
                if let Some(input) = self.chosen(c) {
                    self.handle(input);
                }
            }
            None => {}
        }
    }

    fn pointer_at(&self) -> Option<Point> {
        self.pointer
    }

    fn global_keys(&self) -> Vec<String> {
        self.shared.borrow().app.global_keys().into_iter().map(|(k, _)| k).collect()
    }

    fn one_copy(&self) -> Option<String> {
        self.shared.borrow().app.one_copy()
    }

    fn pulsing(&mut self) -> Option<f64> {
        self.refresh();
        let shown = |n: &&Node<A::Msg>| n.clip.intersect(n.rect).area() > 0.0;
        let each = |n: &Node<A::Msg>| n.el.shimmer.map(|_| 1.0 / 30.0).or(n.el.pulse.map(|_| 1.0 / 20.0));
        self.nodes.iter().filter(|_| !self.env.reduced_motion).filter(shown).filter_map(each).min_by(f64::total_cmp)
    }

    fn set_value(&mut self, id: u64, value: f64) {
        self.refresh();
        if let Some(i) = self.index(id).filter(|i| self.up(*i, |n| n.disabled).is_none()) {
            self.set_number(i, value);
        }
    }

    fn moves_window(&mut self, at: Point) -> bool {
        self.refresh();
        let Some(i) = self.hit(at) else { return false };
        let first = self.up(i, |n| n.el.moves_window || pressable(n) || matches!(n.el.kind, Kind::Input { .. } | Kind::Code { .. }));
        first.is_some_and(|i| self.nodes[i].el.moves_window)
    }
    fn has_menu(&mut self, at: Point) -> bool {
        self.refresh();
        self.hit(at).is_some_and(|i| self.up(i, |n| n.el.popup.as_ref().is_some_and(|p| p.context)).is_some())
    }
    fn prefers_x11(&self) -> bool {
        self.shared.borrow().app.prefers_x11()
    }
    fn merged_title_bar(&self) -> bool {
        self.shared.borrow().app.merged_title_bar()
    }
    fn title_bar_height(&self) -> Option<f64> {
        Self::title_bar(&self.shared.borrow().app)
    }
    fn shows_desktop(&self) -> bool {
        self.shared.borrow().app.shows_desktop()
    }
    fn reveal_row(&mut self, list: u64, row: usize) -> bool {
        self.refresh();
        let Some(i) = self.index(list) else { return false };
        if !matches!(self.nodes[i].el.kind, Kind::List { count, .. } if row < count) {
            return false;
        }
        self.show_row(i, row);
        self.refresh();
        true
    }
    fn carries(&mut self, at: Point) -> bool {
        self.refresh();
        self.hit(at).and_then(|i| self.up(i, |n| n.el.carries.is_some() && !n.disabled)).is_some()
    }
    fn carrying(&self) -> Option<(u64, Option<u64>)> {
        self.carry.as_ref().filter(|c| c.held).map(|c| (c.id, c.over))
    }
    fn drags(&mut self, at: Point) -> bool {
        self.refresh();
        self.hit(at).and_then(|i| self.up(i, |n| n.el.on_drag.is_some() && !n.disabled)).is_some()
    }

    fn languages(&self) -> Vec<String> {
        self.shared.borrow().app.languages()
    }
    fn first_window(&self) -> Window {
        self.shared.borrow().app.first_window()
    }
    fn ask_close(&mut self) -> bool {
        let m = self.shared.borrow().app.closing();
        let ends = m.is_none();
        m.into_iter().for_each(|m| self.send(m));
        ends
    }
    fn came_back(&mut self) {
        let m = self.shared.borrow().app.came_back();
        m.into_iter().for_each(|m| self.send(m));
    }
    fn placed(&mut self, place: crate::Place) {
        let m = self.shared.borrow().app.placed(&self.env.window, place);
        m.into_iter().for_each(|m| self.send(m));
    }
    fn ask_quit(&mut self) -> bool {
        let m = self.shared.borrow().app.leaving();
        let ends = m.is_none();
        m.into_iter().for_each(|m| self.send(m));
        ends
    }
    fn selects(&mut self, at: Point) -> bool {
        self.refresh();
        self.hit(at).is_some_and(|i| self.selectable(i))
    }
    fn zooms(&mut self, at: Point) -> bool {
        self.refresh();
        self.hit(at).and_then(|i| self.up(i, |n| n.el.on_zoom.is_some())).is_some()
    }
    fn windows(&self) -> Vec<Window> {
        self.shared.borrow().app.windows()
    }

    fn open_window(&self, key: &str, env: Env) -> Box<dyn Drive> {
        Box::new(Self::window(self.shared.clone(), Env { window: key.to_owned(), menu_bar: false, ..env }, self.now))
    }

    fn close_window(&mut self, key: &str) {
        let m = self.shared.borrow().app.closed(key);
        if let Some(m) = m {
            self.send(m);
        }
    }

    fn set_inspect(&mut self, on: bool) {
        self.inspect = on;
        self.redraw = true;
    }

    fn inspecting(&self) -> bool {
        self.inspect
    }
}

impl<A: App> Runtime<A> {
    pub(crate) fn take_effects<T>(&mut self, pick: impl Fn(Effect) -> Result<T, Effect>) -> Vec<T> {
        let mut s = self.shared.borrow_mut();
        let mut out = Vec::new();
        for e in std::mem::take(&mut s.effects) {
            match pick(e) {
                Ok(t) => out.push(t),
                Err(e) => s.effects.push(e),
            }
        }
        out
    }

    fn set_number(&mut self, i: usize, v: f64) {
        if let (Some(r), Some(f)) = (self.nodes[i].el.range, self.nodes[i].el.on_set.clone()) {
            self.send(f(v.clamp(r.min, r.max)));
        }
    }

    /// Does what an input is for.
    fn take_input(&mut self, input: Input) {
        match input {
            Input::Alt => self.show_bar(!self.bar_shown),
            Input::Global(keys) => {
                let m = self.shared.borrow().app.global_keys().into_iter().find(|(k, _)| *k == keys);
                m.into_iter().for_each(|(_, m)| self.send_from(None, m));
            }
            Input::Opened(words) => {
                let m = self.shared.borrow().app.opened(&words);
                m.into_iter().for_each(|m| self.send_from(None, m));
            }
            Input::Move(p) => {
                self.moved(p);
                self.live_moved(p);
            }
            Input::Leave => {
                self.live_left();
                self.pointer = None;
                self.hover = None;
                self.redraw = true;
                self.retarget();
                self.hover_changed();
                self.tell_points();
            }
            Input::Down { at, clicks, mods } => {
                self.pointer = Some(at);
                self.down_mods = mods;
                if self.down(at, clicks, mods.shift) {
                    self.live_down(at, Button::Main, clicks, mods);
                }
                self.refresh();
                self.retarget();
            }
            Input::Up(at) => {
                self.live_up(at, Button::Main);
                // Not when it went down: what goes away then would move other things from under the press.
                let outside = std::mem::take(&mut self.outside);
                self.tell_outside(&outside);
                if self.let_go() {
                    self.hover = self.hit(at).map(|i| self.nodes[i].id);
                    self.refresh();
                    self.retarget();
                    return;
                }
                self.drag(at, Phase::End);
                if let Some(s) = &mut self.selected {
                    s.dragging = false;
                }
                if let Some(id) = self.link_down.take().filter(|id| self.link_at(at) == Some(*id)) {
                    self.follow_link(id);
                }
                let pressed = self.pressed.take();
                self.hover = self.hit(at).map(|i| self.nodes[i].id);
                self.redraw = true;
                let double = self.double.take().filter(|id| self.hover_within(*id)).and_then(|id| self.index(id));
                if let Some(m) = double.and_then(|i| self.nodes[i].el.double.clone()) {
                    self.send(m);
                } else if let Some(i) = pressed.filter(|id| self.hover_within(*id)).and_then(|id| self.index(id)) {
                    self.press_with(i, self.down_mods);
                }
                self.refresh();
                self.retarget();
            }
            Input::Context(at) => {
                let owner = self.hit(at).and_then(|i| self.up(i, |n| n.el.popup.as_ref().is_some_and(|p| p.context) && !n.disabled));
                self.close_popups();
                self.tell_outside(&self.outside_of(at));
                if let Some(i) = owner {
                    self.toggle_popup(self.nodes[i].id, Some(at));
                } else if !self.live_down(at, Button::Other, 1, self.live_mods()) {
                    self.text_menu_at(at);
                }
                self.refresh();
            }
            Input::ContextUp(at) => self.live_up(at, Button::Other),
            Input::Middle { at, down: true } if self.live_down(at, Button::Middle, 1, self.live_mods()) => {}
            Input::Middle { at, down } => {
                self.live_up(at, Button::Middle);
                let on =
                    self.hit(at).and_then(|i| self.up(i, |n| n.el.middle.is_some() || n.disabled)).filter(|i| !self.nodes[*i].disabled);
                // What is behind a menu or a dialog isn't pressed.
                let on = on.filter(|i| self.front().is_none_or(|f| self.up(*i, |n| n.id == self.nodes[f].id).is_some()));
                let on = on.map(|i| (self.nodes[i].id, self.nodes[i].el.middle.clone()));
                if down {
                    self.middle = on.map(|o| o.0);
                } else if let (Some(was), Some((id, Some(m)))) = (self.middle.take(), on)
                    && was == id
                {
                    self.send(m);
                }
            }
            Input::Zoom { at, by } => {
                if let Some(i) = self.hit(at).and_then(|i| self.up(i, |n| n.el.on_zoom.is_some() && !n.disabled))
                    && let Some(f) = self.nodes[i].el.on_zoom.clone()
                {
                    let part = self.part(i, at);
                    self.send(f(Zoom { by, part }));
                }
            }
            Input::Drop { at, files } => {
                let f = self.taker(at).and_then(|i| self.nodes[i].el.on_drop.clone());
                self.hold_over(None);
                if let Some(f) = f {
                    self.send(f(files));
                }
            }
            Input::Over(at) => self.hold_over(self.taker(at)),
            Input::OverEnd => self.hold_over(None),
            Input::PasteThing(p) => {
                if let Some(f) = self.paster().and_then(|i| self.nodes[i].el.on_paste.clone()) {
                    self.send(f(p));
                }
            }
            Input::Wheel { at, by, unit } if self.live_wheel(at, by, unit) => {}
            Input::Wheel { at, by, unit } => {
                let by = if unit == WheelUnit::Lines { by * 40.0 } else { by };
                if by.x.abs() > by.y.abs() {
                    let can = |i: usize| self.scroll_x_of(i).is_some_and(|(x, most)| if by.x < 0.0 { x > 0.0 } else { x < most });
                    let mut to = self.hit(at);
                    while let Some(i) = to.filter(|i| !can(*i)) {
                        to = self.nodes[i].parent;
                    }
                    if let Some((i, (x, _))) = to.and_then(|i| Some((i, self.scroll_x_of(i)?))) {
                        self.scroll_x_to(i, x + by.x);
                    }
                    return;
                }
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
            Input::Key { key, mods } => {
                self.key(key, mods);
                self.lives_place_used();
            }
            Input::KeyPlace(place) => self.live_place(place),
            Input::Side { at, forward, down } => {
                let button = if forward { Button::Forward } else { Button::Back };
                if down {
                    self.live_down(at, button, 1, self.live_mods());
                } else {
                    self.live_up(at, button);
                }
            }
            Input::KeyUp { key, mods } => self.live_key_up(&key, mods),
            Input::Held(mods) => self.live_held(mods),
            Input::Front(yes) => self.live_front(yes),
            Input::Text(t) => self.type_text(&t, true),
            Input::Paste(t) => self.type_text(&t.replace("\r\n", "\n"), false),
            Input::Preedit { text: t, selected } => {
                self.live_composing(t.clone(), selected);
                if let Some(s) = self.editor().and_then(|i| self.states.get_mut(&self.nodes[i].id)) {
                    (s.code.composing, s.code.follow) = (t.clone(), true);
                    self.dirty = true;
                }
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

    /// A shortcut from the menu bar.
    fn key_in_menus(&mut self, key: &Key, mods: Mods) -> bool {
        let items = crate::menu::numbered(all_menus(&self.shared.borrow().app, &self.env.window)).1;
        let hit = items
            .into_iter()
            // A key for text that no text took does nothing here either.
            .filter(|(c, ..)| !matches!(c, Chosen::Does(d) if d.stroke().is_some()))
            .find(|(_, enabled, keys)| *enabled && keys.as_deref().and_then(Key::parse).is_some_and(|k| k == (key.clone(), mods)));
        let Some(hit) = hit else { return false };
        self.chosen(hit);
        true
    }

    /// Does what a choice leads to, or gives the key that does.
    fn chosen(&mut self, (what, enabled, _): Numbered<A::Msg>) -> Option<Input> {
        match what {
            _ if !enabled => {}
            Chosen::Message(m) => self.send(m),
            Chosen::Does(d @ (Does::PastePlain | Does::Delete | Does::Speak | Does::StopSpeaking)) => self.do_to_text(d),
            Chosen::Does(d) => match d.stroke() {
                Some(input) => return Some(input),
                None => self.effect(Effect::System(d)),
            },
        }
        None
    }

    /// What menus do to a text and no key does everywhere.
    fn do_to_text(&mut self, what: Does) {
        self.refresh();
        if let Some(id) = self.focused.filter(|id| self.index(*id).is_some_and(|i| matches!(self.nodes[i].el.kind, Kind::Web(_)))) {
            self.web_edits.push((id, crate::WebDo::Edit(what)));
            self.redraw = true;
            return;
        }
        match what {
            Does::PastePlain => self.effect(Effect::PastePlain),
            Does::StopSpeaking => self.effect(Effect::Say(None)),
            Does::Speak => {
                if let Some(text) = self.to_speak() {
                    self.effect(Effect::Say(Some(text)));
                }
            }
            // Without a selection the key would take the next letter.
            _ => {
                let state = self.focused.and_then(|id| Some((self.index(id)?, self.states.get(&id)?)));
                let some = state.is_some_and(|(i, s)| match &self.nodes[i].el.kind {
                    Kind::Input { value, .. } => !s.edit.range(value).is_empty(),
                    Kind::Code { .. } => !s.code.range().is_empty(),
                    _ => false,
                });
                if some {
                    self.handle(Input::Key { key: Key::Delete, mods: Mods::default() });
                }
            }
        }
    }

    pub(crate) fn does(&mut self, what: Does) {
        if let Some(input) = self.chosen((Chosen::Does(what), true, None)) {
            self.handle(input);
        }
    }

    /// The items of the menu bar that is drawn.
    fn bar_items(&self) -> impl Iterator<Item = &Node<A::Msg>> {
        let bar = self.nodes.iter().position(|n| n.el.key.as_deref() == Some("menu-bar"));
        self.nodes.iter().filter(move |n| bar.is_some() && n.parent == bar && n.el.popup.is_some())
    }

    /// Whether a menu of the bar is open.
    fn bar_open(&self) -> bool {
        self.bar_items().any(|n| self.states.get(&n.id).is_some_and(|s| s.open.is_some()))
    }

    /// Whether the keyboard is in the bar or one of its menus.
    fn in_bar(&self) -> bool {
        let on = self.focused.and_then(|id| self.index(id));
        on.is_some_and(|i| self.up(i, |n| n.el.key.as_deref() == Some("menu-bar")).is_some())
    }

    /// Puts the keyboard back where it was before it went to the bar.
    pub(crate) fn leave_bar(&mut self) {
        if self.in_bar() {
            self.focused = self.before_bar.take();
            self.redraw = true;
        }
    }

    /// Goes along the bar with the arrows, or opens a menu of it.
    fn key_in_bar(&mut self, key: &Key) -> bool {
        if self.bar_open() {
            return false;
        }
        let items: Vec<u64> = self.bar_items().map(|n| n.id).collect();
        let Some(at) = items.iter().position(|id| Some(*id) == self.focused) else { return false };
        let on = (*key == Key::Right) != self.env.right_to_left;
        match key {
            Key::Left | Key::Right => self.focus_by_key(items[(at + if on { 1 } else { items.len() - 1 }) % items.len()]),
            Key::Down => match self.index(items[at]) {
                Some(i) => self.press_with(i, Mods::default()),
                None => return false,
            },
            _ => return false,
        }
        true
    }

    /// Shows a menu bar that waits, with the keyboard on it, or takes it away again.
    fn show_bar(&mut self, yes: bool) {
        if !yes && !self.bar_shown || yes && !(self.env.menu_bar && self.shared.borrow().app.menu_bar_waits()) {
            return;
        }
        if !yes {
            self.leave_bar();
        }
        self.dirty = true;
        self.bar_shown = yes;
        if yes {
            self.refresh();
            let first = self.bar_items().next().map(|n| n.id);
            if let Some(id) = first {
                self.focus_by_key(id);
            }
        }
    }
}

/// Corners around something `by` larger on every side.
pub(crate) fn grown(r: RoundedRectRadii, by: f64) -> RoundedRectRadii {
    let grow = |r: f64| (r + by).max(0.0);
    RoundedRectRadii::new(grow(r.top_left), grow(r.top_right), grow(r.bottom_right), grow(r.bottom_left))
}
