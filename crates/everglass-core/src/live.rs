use std::io::{Read, Write};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use kurbo::{Point, Rect, Vec2};

use crate::app::{App, Waker};
use crate::el::{Kind, Pointer};
use crate::image::{Image, LARGEST, Shared};
use crate::input::{Key, KeyPlace, Mods, WheelUnit};
use crate::runtime::{Runtime, inner};

/// The picture of another program, or of another part of this one, to show with [`live_view`](crate::live_view). Cheap to
/// clone: keep it in the app's state. What it shows comes from its [`Feed`], and only the newest picture counts.
#[derive(Clone)]
pub struct Live(Arc<Data>);

struct Data {
    id: u64,
    now: Mutex<Now>,
}

#[derive(Default)]
struct Now {
    /// Counts everything that was told, so that a window sees whether there is something new.
    version: u64,
    pictures: u64,
    picture: Option<Image>,
    pointer: Pointer,
    caret: Option<Rect>,
    said: String,
    ended: Option<String>,
    /// The windows were woken and haven't looked yet. Once is enough for them.
    woken: bool,
    wakers: Vec<Waker>,
}

impl PartialEq for Live {
    fn eq(&self, o: &Self) -> bool {
        self.0.id == o.0.id
    }
}

impl std::fmt::Debug for Live {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Live {} {:?}", self.0.id, self.picture())
    }
}

/// The longest text that is taken from [`Feed::say`], in bytes.
const MOST_SAID: usize = 100_000;

impl Live {
    /// One without a picture yet, and the feed that gives it pictures.
    pub fn new() -> (Self, Feed) {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let data = Arc::new(Data { id, now: Mutex::default() });
        let feed = Feed(Arc::new(Tail(Arc::downgrade(&data))));
        (Self(data), feed)
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.0.now.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The newest picture.
    pub fn picture(&self) -> Option<Image> {
        self.now().picture.clone()
    }

    /// How many pictures came so far. When it stays the same for long, the other program may hang.
    pub fn pictures(&self) -> u64 {
        self.now().pictures
    }

    /// Why no more pictures come, once that is so.
    pub fn ended(&self) -> Option<String> {
        self.now().ended.clone()
    }
}

/// Gives a [`Live`] its pictures, from any thread. When the last clone of it goes, the picture has ended.
#[derive(Clone)]
pub struct Feed(Arc<Tail>);

struct Tail(Weak<Data>);

impl Drop for Tail {
    fn drop(&mut self) {
        tell(&self.0, |n| n.ended = Some("No more pictures come.".into()));
    }
}

/// False when it has ended or no one has the picture any more.
fn tell(to: &Weak<Data>, what: impl FnOnce(&mut Now)) -> bool {
    let Some(data) = to.upgrade() else { return false };
    let wake = {
        let mut n = data.now.lock().unwrap_or_else(|e| e.into_inner());
        if n.ended.is_some() {
            return false;
        }
        what(&mut n);
        n.version += 1;
        if std::mem::replace(&mut n.woken, true) { Vec::new() } else { n.wakers.clone() }
    };
    // Not while it is locked: whoever wakes may look at once.
    for w in wake {
        if let Some(wake) = w.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            wake();
        }
    }
    true
}

impl Feed {
    /// Shows this picture from now on. One that no window got to show yet is left out. False when it is time to stop: the
    /// picture has ended, or the app let go of it.
    pub fn show(&self, frame: Frame) -> bool {
        tell(&self.0.0, |n| (n.picture, n.pictures) = (Some(frame.0), n.pictures + 1))
    }

    /// What the mouse pointer looks like over it.
    pub fn point(&self, pointer: Pointer) -> bool {
        tell(&self.0.0, |n| n.pointer = pointer)
    }

    /// Where text goes that is typed now, in points from the upper left corner. An input method shows its window there. With
    /// None nothing is written, and there is no input method.
    pub fn caret(&self, at: Option<Rect>) -> bool {
        tell(&self.0.0, |n| n.caret = at.filter(|r| r.is_finite()).map(|r| r.abs()))
    }

    /// What the picture shows, in words, for screen readers and agents. Of a very long text the beginning is taken.
    pub fn say(&self, text: impl Into<String>) -> bool {
        let mut text = text.into();
        text.truncate(text.floor_char_boundary(MOST_SAID));
        tell(&self.0.0, |n| n.said = text)
    }

    /// No more pictures come, and why. The last one stays.
    pub fn end(&self, why: impl Into<String>) -> bool {
        tell(&self.0.0, |n| n.ended = Some(why.into()))
    }

    /// Shows what another program writes with [`Frame::write`] into a pipe or a socket, until that ends or the app lets go of
    /// the picture. It waits for the other program, so give it a thread of its own. At the first thing that isn't a picture
    /// it stops, and says what was wrong.
    pub fn read(&self, mut from: impl Read) -> Result<(), String> {
        let done = self.read_all(&mut from);
        self.end(done.as_ref().err().map_or("The other program has ended.", String::as_str));
        done
    }

    fn read_all(&self, from: &mut impl Read) -> Result<(), String> {
        let mut bytes = Vec::new();
        loop {
            let mut head = [0; HEAD];
            match fill(from, &mut head)? {
                0 => return Ok(()),
                HEAD => {}
                _ => return Err("The other program ended in the middle of a picture.".into()),
            }
            let word = |i: usize| u32::from_le_bytes([head[i * 4], head[i * 4 + 1], head[i * 4 + 2], head[i * 4 + 3]]);
            if head[..4] != MARK {
                return Err("The other program sent something that isn't a picture.".into());
            }
            let (width, height, stride) = (word(1), word(2), word(3) as usize);
            let order = match word(4) {
                0 => Order::Rgba,
                1 => Order::Bgra,
                n => return Err(format!("The other program sent a picture in the unknown format {n}.")),
            };
            let long = room(width, height, stride)?;
            if stride > width as usize * 4 + MOST_GAP {
                return Err(format!("The rows of a picture {width} wide can't be {stride} bytes apart."));
            }
            // It grows with what comes: a few bytes that promise much don't take the memory for it.
            bytes.clear();
            from.by_ref().take(long as u64).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            if bytes.len() < long {
                return Err("The other program ended in the middle of a picture.".into());
            }
            if !self.show(Frame::pixels(width, height, stride, order, &bytes)?) {
                return Ok(());
            }
        }
    }
}

/// How a picture begins in a pipe: a mark, its width and height, the bytes from one row to the next, and the format.
const MARK: [u8; 4] = *b"EGP1";
const HEAD: usize = 20;
/// The most bytes between two rows in a pipe.
const MOST_GAP: usize = 4096;

/// Reads until it is full or there is nothing more, and gives how much there was.
fn fill(from: &mut impl Read, to: &mut [u8]) -> Result<usize, String> {
    let mut have = 0;
    while have < to.len() {
        match from.read(&mut to[have..]) {
            Ok(0) => break,
            Ok(n) => have += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(have)
}

/// The order of the four bytes of a pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// Red, green, blue, and one that isn't used.
    Rgba,
    /// Blue, green, red, and one that isn't used.
    Bgra,
}

/// One picture for a [`Feed`].
#[derive(Clone, Debug, PartialEq)]
pub struct Frame(Image);

/// How many bytes a picture takes, when it can be one.
fn room(width: u32, height: u32, stride: usize) -> Result<usize, String> {
    if width == 0 || height == 0 || width > LARGEST || height > LARGEST {
        return Err(format!("A picture can't be {width} by {height}: each side has 1 to {LARGEST} pixels."));
    }
    let row = width as usize * 4;
    if stride < row {
        return Err(format!("Rows {stride} bytes apart are too short for {width} pixels."));
    }
    // The last row ends with its last pixel.
    stride.checked_mul(height as usize - 1).and_then(|n| n.checked_add(row)).ok_or_else(|| "The picture is too large.".into())
}

impl Frame {
    /// From rows of pixels in sRGB with four bytes each, `stride` bytes from the start of one to the start of the next. They
    /// are copied. The fourth byte isn't used: nothing shines through the picture. An error when the numbers and the bytes
    /// don't fit together, so they may come from a program that isn't trusted.
    pub fn pixels(width: u32, height: u32, stride: usize, order: Order, bytes: &[u8]) -> Result<Self, String> {
        let long = room(width, height, stride)?;
        if bytes.len() < long {
            return Err(format!("A picture of {width} by {height} has {long} bytes, and there are {}.", bytes.len()));
        }
        let row = width as usize * 4;
        let mut out = vec![0; row * height as usize];
        for (to, from) in out.chunks_exact_mut(row).zip(bytes.chunks(stride)) {
            let pairs = to.as_chunks_mut::<4>().0.iter_mut().zip(from.as_chunks::<4>().0);
            match order {
                Order::Rgba => pairs.for_each(|(to, [r, g, b, _])| *to = [*r, *g, *b, 255]),
                Order::Bgra => pairs.for_each(|(to, [b, g, r, _])| *to = [*r, *g, *b, 255]),
            }
        }
        Image::brief(width, height, out).map(Self).ok_or_else(|| "The picture is too large.".into())
    }

    /// From memory that the graphics card has as well, without a copy. It mustn't change any more.
    pub fn shared(from: Arc<dyn Shared>) -> Result<Self, String> {
        let (width, height) = from.size();
        room(width, height, width as usize * 4)?;
        Image::shared(from).map(Self).ok_or_else(|| "The picture is too large.".into())
    }

    /// Its width in pixels.
    pub fn width(&self) -> u32 {
        self.0.width()
    }
    /// Its height in pixels.
    pub fn height(&self) -> u32 {
        self.0.height()
    }

    /// Writes a picture into a pipe or a socket, for [`Feed::read`] in another program.
    pub fn write(mut to: impl Write, width: u32, height: u32, stride: usize, order: Order, bytes: &[u8]) -> std::io::Result<()> {
        let bad = |why: String| std::io::Error::new(std::io::ErrorKind::InvalidInput, why);
        let long = room(width, height, stride).map_err(bad)?;
        let bytes = bytes.get(..long).ok_or_else(|| bad("There are too few bytes for the picture.".into()))?;
        let far = u32::try_from(stride).map_err(|_| bad("The rows are too far apart.".into()))?;
        let mut head = MARK.to_vec();
        for n in [width, height, far, u32::from(order == Order::Bgra)] {
            head.extend(n.to_le_bytes());
        }
        to.write_all(&head)?;
        to.write_all(bytes)?;
        to.flush()
    }
}

/// A mouse button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// The one that presses things, usually the left one. A finger is this one too.
    Main,
    /// The one that opens a menu, usually the right one.
    Other,
    /// The middle one, usually the wheel.
    Middle,
    /// The one that goes back, usually at the side.
    Back,
    /// The one that goes forward, usually at the side.
    Forward,
}

/// What a [`live_view`](crate::live_view) has to pass on to whatever draws its picture. Places are in points from its upper
/// left corner.
#[derive(Clone, Debug, PartialEq)]
pub enum LiveEvent {
    /// So large a picture fills it: told first, and whenever that changes.
    Size {
        /// In pixels.
        width: u32,
        /// In pixels.
        height: u32,
        /// How many pixels a point has.
        scale: f64,
    },
    /// It has the keyboard now, or lost it. Then every key counts as let go.
    Focus(bool),
    /// What is held on the keyboard now.
    Mods(Mods),
    /// The pointer is here. While a button is held it may be outside.
    Moved {
        /// The place.
        at: Point,
        /// What is held on the keyboard.
        mods: Mods,
    },
    /// The pointer isn't over it any more.
    Left,
    /// A button went down.
    Pressed {
        /// The place.
        at: Point,
        /// Which one.
        button: Button,
        /// How many times in a row: 2 for a double click.
        clicks: u8,
        /// What is held on the keyboard.
        mods: Mods,
    },
    /// A button that went down on it was let go, here or outside.
    Released {
        /// The place.
        at: Point,
        /// Which one.
        button: Button,
        /// As when it went down.
        clicks: u8,
        /// What is held on the keyboard.
        mods: Mods,
    },
    /// The wheel or two fingers on a trackpad.
    Wheel {
        /// Where the pointer is.
        at: Point,
        /// How far, down and to the right.
        by: Vec2,
        /// What it is counted in.
        unit: WheelUnit,
        /// What is held on the keyboard.
        mods: Mods,
    },
    /// A key went down or was let go. One that writes is followed by [`Text`](Self::Text).
    Key {
        /// The key.
        key: Key,
        /// Which one it is on the keyboard, whatever it writes.
        place: KeyPlace,
        /// Whether it went down.
        down: bool,
        /// It is held, and the keyboard repeats it.
        again: bool,
        /// What is held with it.
        mods: Mods,
    },
    /// Finished text: typed, pasted, dictated, or from an input method.
    Text(String),
    /// Text an input method is still composing, to show at the caret. Empty when it stops, also when it was called off.
    Composing {
        /// The text, in place of the one before.
        text: String,
        /// What is selected in it, from where to where, in bytes of `text`. Both are the same for a caret. They never cut a letter.
        selected: (usize, usize),
    },
    /// No more pictures come, and why.
    Ended(String),
}

/// What the live pictures in a window were told.
#[derive(Default)]
pub(crate) struct Lives {
    told: Vec<Told>,
    mods: Mods,
    /// The keys that went down on the one with the keyboard.
    keys: Vec<(Key, KeyPlace)>,
    /// Where the key is that comes next.
    place: Option<KeyPlace>,
    /// The buttons that went down on one of them: which, how often in a row, and on which element.
    held: Vec<(Button, u8, u64)>,
    /// Which one the pointer is over.
    over: Option<u64>,
    /// Another window has the keyboard.
    away: bool,
}

struct Told {
    /// The element.
    id: u64,
    live: Live,
    size: Option<(u32, u32, f64)>,
    focused: bool,
    composing: bool,
    seen: u64,
    ended: bool,
}

fn live_of<M>(n: &crate::runtime::Node<M>) -> Option<&Live> {
    if let Kind::Live(l) = &n.el.kind { Some(l) } else { None }
}

impl<A: App> Runtime<A> {
    /// The live pictures of this window.
    fn lives_on(&self) -> Vec<usize> {
        self.moving.iter().copied().filter(|i| live_of(&self.nodes[*i]).is_some()).collect()
    }

    pub(crate) fn any_live(&self) -> bool {
        self.moving.iter().any(|i| live_of(&self.nodes[*i]).is_some())
    }

    fn usable(&self, i: usize) -> bool {
        self.up(i, |n| n.disabled).is_none()
    }

    /// The one that has the keyboard.
    pub(crate) fn live_typist(&self) -> Option<usize> {
        self.index(self.focused?).filter(|i| live_of(&self.nodes[*i]).is_some() && self.usable(*i))
    }

    fn tell_live(&mut self, i: usize, e: LiveEvent) {
        if let Some(m) = self.nodes[i].el.on_live.clone().and_then(|f| f(e)) {
            self.send(m);
        }
    }

    fn in_live(&self, i: usize, at: Point) -> Point {
        at - inner(&self.nodes[i]).origin().to_vec2()
    }

    /// The one a press here reaches.
    fn live_at(&self, at: Point) -> Option<usize> {
        let i = self.hit(at).filter(|i| live_of(&self.nodes[*i]).is_some() && self.usable(*i))?;
        // What is behind a menu or a dialog isn't pressed.
        self.front().is_none_or(|f| self.up(i, |n| n.id == self.nodes[f].id).is_some()).then_some(i)
    }

    /// Tells those that are new or changed how large they are and whether they have the keyboard.
    pub(crate) fn tell_lives(&mut self) {
        let on = self.lives_on();
        if on.is_empty() && self.lives.told.is_empty() {
            return;
        }
        let same = |t: &Told, n: &crate::runtime::Node<A::Msg>| t.id == n.id && live_of(n) == Some(&t.live);
        let gone = |t: &Told| !on.iter().any(|i| same(t, &self.nodes[*i]));
        let lost = self.lives.told.iter().any(|t| t.focused && gone(t));
        let kept = std::mem::take(&mut self.lives.told).into_iter().filter(|t| !gone(t)).collect();
        self.lives.told = kept;
        if lost {
            self.lives.keys.clear();
        }
        let typist = self.live_typist().filter(|_| !self.lives.away);
        let mut events = Vec::new();
        for i in on {
            let Some(live) = live_of(&self.nodes[i]).cloned() else { continue };
            let id = self.nodes[i].id;
            let (r, scale) = (inner(&self.nodes[i]), self.env.scale);
            let k = self.lives.told.iter().position(|t| t.id == id).unwrap_or_else(|| {
                let waker = self.shared.borrow().proxy.waker.clone();
                let mut now = live.now();
                if !now.wakers.iter().any(|w| Arc::ptr_eq(w, &waker)) {
                    now.wakers.push(waker);
                }
                drop(now);
                self.lives.told.push(Told { id, live, size: None, focused: false, composing: false, seen: 0, ended: false });
                self.lives.told.len() - 1
            });
            let t = &mut self.lives.told[k];
            let pixels = |long: f64| (long * scale).round().clamp(0.0, f64::from(LARGEST)) as u32;
            let size = (pixels(r.width()), pixels(r.height()), scale);
            if size.0 > 0 && size.1 > 0 && t.size != Some(size) {
                t.size = Some(size);
                events.push((i, LiveEvent::Size { width: size.0, height: size.1, scale }));
            }
            let focused = typist == Some(i);
            if focused != t.focused {
                t.focused = focused;
                if !focused {
                    self.lives.keys.clear();
                    if std::mem::take(&mut t.composing) {
                        events.push((i, LiveEvent::Composing { text: String::new(), selected: (0, 0) }));
                    }
                }
                events.push((i, LiveEvent::Focus(focused)));
                if focused && self.lives.mods != Mods::default() {
                    events.push((i, LiveEvent::Mods(self.lives.mods)));
                }
            }
        }
        events.into_iter().for_each(|(i, e)| self.tell_live(i, e));
    }

    /// Looks whether there are new pictures, and whether one has ended.
    pub(crate) fn look_at_lives(&mut self) {
        let mut ended = Vec::new();
        for i in self.lives_on() {
            let (id, seen) = (self.nodes[i].id, self.nodes[i].clip.intersect(self.nodes[i].rect).area() > 0.0);
            let Some(t) = self.lives.told.iter_mut().find(|t| t.id == id) else { continue };
            let mut now = t.live.0.now.lock().unwrap_or_else(|e| e.into_inner());
            now.woken = false;
            self.redraw |= now.version != t.seen && seen;
            t.seen = now.version;
            if let Some(why) = now.ended.clone().filter(|_| !t.ended) {
                t.ended = true;
                ended.push((i, LiveEvent::Ended(why)));
            }
        }
        ended.into_iter().for_each(|(i, e)| self.tell_live(i, e));
    }

    pub(crate) fn live_moved(&mut self, at: Point) {
        let mods = self.lives.mods;
        let held = self.lives.held.first().and_then(|h| self.index(h.2));
        let on = held.or_else(|| self.live_at(at));
        let id = on.map(|i| self.nodes[i].id);
        if self.lives.over != id {
            self.live_left();
        }
        if let Some(i) = on {
            self.lives.over = id;
            self.tell_live(i, LiveEvent::Moved { at: self.in_live(i, at), mods });
        }
    }

    pub(crate) fn live_left(&mut self) {
        // A button that is held keeps it.
        if self.lives.held.is_empty()
            && let Some(i) = self.lives.over.take().and_then(|id| self.index(id))
        {
            self.tell_live(i, LiveEvent::Left);
        }
    }

    /// A button went down. True when it was on a live picture.
    pub(crate) fn live_down(&mut self, at: Point, button: Button, clicks: u8, mods: Mods) -> bool {
        // The system may have kept the last release for itself.
        self.live_up(at, button);
        let Some(i) = self.live_at(at) else { return false };
        let id = self.nodes[i].id;
        if self.can_focus(id) {
            (self.focused, self.redraw) = (Some(id), true);
        }
        self.lives.mods = mods;
        self.lives.over = Some(id);
        self.lives.held.push((button, clicks, id));
        self.tell_lives();
        self.tell_live(i, LiveEvent::Pressed { at: self.in_live(i, at), button, clicks, mods });
        true
    }

    pub(crate) fn live_up(&mut self, at: Point, button: Button) {
        let Some(k) = self.lives.held.iter().position(|h| h.0 == button) else { return };
        let (_, clicks, id) = self.lives.held.remove(k);
        let mods = self.lives.mods;
        if let Some(i) = self.index(id) {
            self.tell_live(i, LiveEvent::Released { at: self.in_live(i, at), button, clicks, mods });
        }
        if self.live_at(at).is_none_or(|i| self.nodes[i].id != id) {
            self.live_left();
        }
    }

    /// True when it was over a live picture.
    pub(crate) fn live_wheel(&mut self, at: Point, by: Vec2, unit: WheelUnit) -> bool {
        let Some(i) = self.live_at(at) else { return false };
        self.tell_live(i, LiveEvent::Wheel { at: self.in_live(i, at), by, unit, mods: self.lives.mods });
        true
    }

    pub(crate) fn live_mods(&self) -> Mods {
        self.lives.mods
    }

    pub(crate) fn live_held(&mut self, mods: Mods) {
        let was = std::mem::replace(&mut self.lives.mods, mods);
        let Some(i) = self.live_typist().filter(|_| was != mods) else { return };
        // A Mac doesn't say that a key was let go while Command was held.
        if was.meta && !mods.meta {
            for (key, place) in std::mem::take(&mut self.lives.keys) {
                self.tell_live(i, LiveEvent::Key { key, place, down: false, again: false, mods });
            }
        }
        self.tell_live(i, LiveEvent::Mods(mods));
    }

    /// The window got the keyboard, or lost it.
    pub(crate) fn live_front(&mut self, front: bool) {
        self.lives.away = !front;
        if !front {
            self.lives.mods = Mods::default();
        }
        self.tell_lives();
    }

    pub(crate) fn live_key(&mut self, i: usize, key: Key, mods: Mods) {
        let place = self.lives.place.take().unwrap_or_else(|| key.usual_place());
        let one = (key.clone(), place.clone());
        let again = self.lives.keys.contains(&one);
        if !again {
            self.lives.keys.push(one);
        }
        self.tell_live(i, LiveEvent::Key { key, place, down: true, again, mods });
    }

    /// The key went elsewhere, so the next one isn't there.
    pub(crate) fn lives_place_used(&mut self) {
        self.lives.place = None;
    }

    pub(crate) fn live_place(&mut self, place: KeyPlace) {
        self.lives.place = Some(place);
    }

    pub(crate) fn live_key_up(&mut self, key: &Key, mods: Mods) {
        let at = self.lives.place.take();
        let Some(k) = self.lives.keys.iter().position(|k| k.0 == *key && at.as_ref().is_none_or(|p| *p == k.1)) else { return };
        let (key, place) = self.lives.keys.remove(k);
        if let Some(i) = self.live_typist() {
            self.tell_live(i, LiveEvent::Key { key, place, down: false, again: false, mods });
        }
    }

    pub(crate) fn live_text(&mut self, i: usize, text: &str) {
        if !text.is_empty() {
            self.tell_live(i, LiveEvent::Text(text.to_owned()));
        }
    }

    pub(crate) fn live_composing(&mut self, text: String, selected: Option<(usize, usize)>) {
        let Some(i) = self.live_typist() else { return };
        let id = self.nodes[i].id;
        let Some(t) = self.lives.told.iter_mut().find(|t| t.id == id) else { return };
        // Empty ones come before every text too.
        if std::mem::replace(&mut t.composing, !text.is_empty()) || !text.is_empty() {
            let at = |n: usize| text.floor_char_boundary(n);
            let (a, b) = selected.map_or((text.len(), text.len()), |(a, b)| (at(a.min(b)), at(a.max(b))));
            self.tell_live(i, LiveEvent::Composing { text, selected: (a, b) });
        }
    }

    /// Where its caret is in the window. The other program may say anything, so it is kept inside.
    pub(crate) fn live_caret(&self, i: usize) -> Option<Rect> {
        let room = inner(&self.nodes[i]);
        let c = live_of(&self.nodes[i])?.now().caret? + room.origin().to_vec2();
        let (x, y) = (|x: f64| x.clamp(room.x0, room.x1), |y: f64| y.clamp(room.y0, room.y1));
        Some(Rect::new(x(c.x0), y(c.y0), x(c.x1), y(c.y1)))
    }

    pub(crate) fn live_pointer(&self, i: usize) -> Option<Pointer> {
        live_of(&self.nodes[i]).map(|l| l.now().pointer)
    }

    pub(crate) fn live_said(&self, i: usize) -> Option<String> {
        live_of(&self.nodes[i]).map(|l| l.now().said.clone()).filter(|s| !s.is_empty())
    }
}

/// Where a picture goes, pixel for pixel, from the upper left corner of its room.
pub(crate) fn place(image: &Image, room: Rect, scale: f64) -> Rect {
    let whole = |x: f64| (x * scale).round() / scale;
    let size = (f64::from(image.width()) / scale, f64::from(image.height()) / scale);
    Rect::from_origin_size((whole(room.x0), whole(room.y0)), size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_that_does_not_fit_its_numbers_is_refused() {
        let ok = |w, h, stride, n: usize| Frame::pixels(w, h, stride, Order::Bgra, &vec![7; n]).is_ok();
        assert!(ok(2, 2, 8, 16));
        assert!(ok(2, 2, 12, 20), "the last row ends with its last pixel");
        for (w, h, stride, n) in [
            (2, 2, 12, 19),
            (2, 2, 7, 64),
            (0, 2, 8, 64),
            (2, 0, 8, 64),
            (LARGEST + 1, 1, 40000, 40000),
            (1, LARGEST + 1, 4, 40000),
            (u32::MAX, u32::MAX, usize::MAX, 64),
            (2, 8192, usize::MAX, 64),
            (2, 2, usize::MAX, 64),
        ] {
            assert!(!ok(w, h, stride, n), "{w} {h} {stride} {n}");
        }
        // One in shared memory is read when someone wants it, and nothing shines through it either.
        struct There(Option<Vec<u8>>);
        impl Shared for There {
            fn size(&self) -> (u32, u32) {
                (1, 2)
            }
            fn pixels(&self) -> Option<Vec<u8>> {
                self.0.clone()
            }
        }
        let shared = |p| Frame::shared(Arc::new(There(p))).unwrap().0.pixels().to_vec();
        assert_eq!(shared(Some(vec![1, 2, 3, 0, 4, 5, 6, 9])), [1, 2, 3, 255, 4, 5, 6, 255]);
        let black = [0, 0, 0, 255, 0, 0, 0, 255];
        assert_eq!((shared(None), shared(Some(vec![1; 7]))), (black.to_vec(), black.to_vec()));
        let f = Frame::pixels(1, 2, 6, Order::Bgra, &[1, 2, 3, 0, 9, 9, 4, 5, 6, 0]).unwrap();
        assert_eq!(***f.0.pixels(), [3, 2, 1, 255, 6, 5, 4, 255]);
    }

    fn piped(change: impl Fn(&mut Vec<u8>)) -> (Live, Result<(), String>) {
        let mut pipe = Vec::new();
        for red in [10, 20] {
            Frame::write(&mut pipe, 2, 2, 12, Order::Rgba, &[red; 24]).unwrap();
        }
        change(&mut pipe);
        let (live, feed) = Live::new();
        let read = feed.read(&pipe[..]);
        (live, read)
    }

    #[test]
    fn a_pipe_is_read_until_it_ends_or_makes_no_sense() {
        let (live, read) = piped(|_| {});
        assert_eq!((read, live.pictures(), live.picture().unwrap().pixels()[0]), (Ok(()), 2, 20));
        assert!(live.ended().is_some());
        let one = (HEAD + 20) * 2 / 2;
        type Harm = Box<dyn Fn(&mut Vec<u8>)>;
        let harm: Vec<Harm> = vec![
            Box::new(move |p| p.truncate(one + 5)),
            Box::new(|p| p.truncate(HEAD + 20 + HEAD + 3)),
            Box::new(move |p| p[one] = b'x'),
            Box::new(move |p| p[one + 4..one + 8].fill(255)),
            Box::new(move |p| p[one + 8..one + 12].fill(0)),
            Box::new(move |p| p[one + 12..one + 16].fill(255)),
            Box::new(move |p| p[one + 16] = 2),
        ];
        for (k, harm) in harm.into_iter().enumerate() {
            let (live, read) = piped(harm);
            assert!(read.is_err(), "{k}");
            assert_eq!((live.pictures(), live.ended()), (1, read.err()), "{k}");
        }
    }

    #[test]
    fn a_feed_knows_when_to_stop_and_a_picture_when_it_ended() {
        let frame = || Frame::pixels(1, 1, 4, Order::Rgba, &[0; 4]).unwrap();
        let (live, feed) = Live::new();
        assert!(feed.clone().show(frame()));
        assert_eq!(live.ended(), None);
        feed.caret(Some(Rect::new(f64::NAN, 0.0, 1.0, 1.0)));
        assert_eq!(live.now().caret, None);
        feed.say("é".repeat(MOST_SAID));
        assert_eq!(live.now().said.len(), MOST_SAID);
        drop(feed);
        assert!(live.ended().is_some() && live.picture().is_some());
        let (live, feed) = Live::new();
        assert!(feed.end("Enough.") && !feed.show(frame()));
        drop(live);
        let (live, feed) = Live::new();
        drop(live);
        assert!(!feed.show(frame()));
    }
}
