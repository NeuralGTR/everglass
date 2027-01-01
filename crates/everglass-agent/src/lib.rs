//! Lets AI agents and tests use an Everglass app without a screen.
//!
//! A [`Session`] uses the app the way a person would: it finds things by what they are called, presses them where they
//! are, and is told when something is in the way. [`serve`] offers the same to any AI agent that speaks the Model
//! Context Protocol.
#![warn(missing_docs)]

mod clip;
mod mcp;
mod record;
mod sheet;
mod step;

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use everglass_core::{
    Change, Does, Drive, Env, Finding, Heard, Image, Input, Item, Key, LiveSound, Located, Menu, Mods, NodeInfo, Notice, PaintMode, Pasted,
    Point, Role, Size, Sound, SoundDo, SoundTold, SpellAsk, Vec2, WebAsk, WebDo, WebEvent, WebView, WheelUnit, spelled_words,
};
pub use everglass_paint::Picture;
pub use mcp::serve;
pub use record::Recorder;
pub use step::{Place, Step};

/// An app in the hands of an agent or a test. Its clock only moves when it is told to.
pub struct Session {
    /// The first window and the others, each with its key.
    windows: Vec<(String, Box<dyn Drive>)>,
    /// The one in front.
    on: usize,
    notices: Vec<Notice>,
    seen: Vec<NodeInfo>,
    steps: Vec<Step>,
    copied: String,
    picture_copied: Option<Image>,
    opened: Vec<String>,
    clip: Option<clip::Clip>,
    dictionary: Option<Dictionary>,
    /// The app hid its first window.
    /// The keys of the windows the app has hidden.
    hidden: Vec<String>,
    /// The menus did what ends the app.
    ended: bool,
    does: Vec<Does>,
    said: Vec<Option<String>>,
    looked_up: Vec<String>,
    /// What the app told its web views.
    pages: Vec<WebDo>,
    /// The user allows the microphone.
    microphone: bool,
    /// What the app played, and with which key.
    played: Vec<(String, Sound)>,
    playing: Vec<Playing>,
    /// What is fed while it plays. Nothing of it is kept.
    fed: Vec<(u64, String, LiveSound)>,
    /// The keys of what is held.
    held: Vec<String>,
    listening: Vec<(u64, String)>,
    /// When sounds were last let go on.
    sounded: f64,
}

/// A piece that isn't over.
struct Playing {
    id: u64,
    key: String,
    left: f64,
}

/// What a word should have been, or none when it is right.
type Dictionary = Box<dyn FnMut(&str, &str) -> Option<Vec<String>>>;

/// One problem, and every situation it shows up in.
#[derive(Clone, Debug)]
pub struct Everywhere {
    /// What was found.
    pub finding: Finding,
    /// Where it was found, such as `375x812, dark`.
    pub situations: Vec<String>,
}

const FRAME: f64 = 1.0 / 60.0;

impl Session {
    /// An app without a window, as it is when it starts.
    pub fn new(app: impl Drive + 'static) -> Self {
        let mut s = Self {
            windows: vec![(String::new(), Box::new(app))],
            on: 0,
            notices: Vec::new(),
            seen: Vec::new(),
            steps: Vec::new(),
            copied: String::new(),
            picture_copied: None,
            opened: Vec::new(),
            clip: None,
            dictionary: None,
            hidden: Vec::new(),
            ended: false,
            does: Vec::new(),
            said: Vec::new(),
            looked_up: Vec::new(),
            pages: Vec::new(),
            microphone: true,
            played: Vec::new(),
            playing: Vec::new(),
            fed: Vec::new(),
            held: Vec::new(),
            listening: Vec::new(),
            sounded: 0.0,
        };
        s.app().be_patient(true);
        s.settle();
        s.seen = s.app().nodes();
        s
    }

    /// Checks the spelling in fields that ask for it. `meant` gets a word and the language it is in, and says what it should
    /// have been: nothing when it is right. Without this no word is marked, so that a test doesn't depend on the system.
    pub fn dictionary(&mut self, meant: impl FnMut(&str, &str) -> Option<Vec<String>> + 'static) {
        self.dictionary = Some(Box::new(meant));
        self.settle();
    }

    /// The app itself, for what no step does.
    pub fn app(&mut self) -> &mut dyn Drive {
        &mut *self.windows[self.on].1
    }

    /// Everything on screen, now.
    pub fn nodes(&mut self) -> Vec<NodeInfo> {
        self.app().nodes()
    }

    /// The text last copied by the app.
    pub fn copied(&self) -> &str {
        &self.copied
    }

    /// The picture last copied by the app, when nothing else was copied after it.
    pub fn copied_picture(&self) -> Option<&Image> {
        self.picture_copied.as_ref()
    }

    /// Whether the app asked to end.
    pub fn ended(&mut self) -> bool {
        self.ended || self.app().quitting()
    }

    /// Whether the app hid its first window with [`Cx::hide`](everglass_core::Cx::hide).
    pub fn hidden(&self) -> bool {
        self.hidden.iter().any(String::is_empty)
    }

    /// What the menus asked of the window or the system, such as to make it small. Nothing is really done.
    pub fn asked(&self) -> &[Does] {
        &self.does
    }

    /// What the app told its web views to do. No page is ever loaded without a window.
    pub fn pages(&self) -> &[WebDo] {
        &self.pages
    }

    /// Plays the page in a web view: tells the app that this happened there.
    pub fn page(&mut self, selector: &str, event: WebEvent) -> Result<(), String> {
        let id = self.web(selector)?.id;
        self.app().web_told(id, event);
        self.settle();
        Ok(())
    }

    /// Plays the page in a web view that wants something. Gives the app's answer, and tells the app when it was no, as a
    /// window does.
    pub fn page_asks(&mut self, selector: &str, ask: WebAsk) -> Result<bool, String> {
        let yes = self.web(selector)?.web.allows(&ask);
        if !yes {
            self.page(selector, WebEvent::Refused(ask))?;
        }
        Ok(yes)
    }

    fn web(&mut self, selector: &str) -> Result<WebView, String> {
        let id = self.find(selector)?.id;
        self.app().web_views().into_iter().find(|w| w.id == id).ok_or_else(|| format!("{selector} is no web view."))
    }

    /// Everything the app played, with the key of each. Nothing is ever heard without a window. A piece is over once the
    /// app's clock went on for as long as it is, as with [`wait`](Self::wait). What is played live is not in it.
    pub fn played(&self) -> &[(String, Sound)] {
        &self.played
    }

    /// Whether the user allows the microphone from now on. Without this it is allowed.
    pub fn microphone(&mut self, allowed: bool) {
        self.microphone = allowed;
    }

    /// Lets the app hear a sound where it listens with this key. The real microphone is never used without a window.
    pub fn hear(&mut self, key: &str, sound: &Sound) -> Result<(), String> {
        let id = self.listening.iter().find(|l| l.1 == key).map(|l| l.0);
        let id = id.ok_or_else(|| format!("The app doesn't listen with the key {key:?}."))?;
        let sound = sound.mono(sound.rate());
        // In pieces, as a microphone gives it.
        for part in sound.samples().chunks((sound.rate() as usize / 20).max(1)) {
            let part = Sound::new(sound.rate(), 1, part);
            self.app().sound_told(id, SoundTold::Heard(Heard::Sound(part)));
            self.effects();
        }
        self.settle();
        Ok(())
    }

    /// Answers the app's question where the user is. The system is never asked without a window.
    pub fn locate(&mut self, place: Located) -> Result<(), String> {
        let waiting = self.app().locating();
        if waiting.is_empty() {
            return Err("The app isn't asking where the user is.".into());
        }
        waiting.into_iter().for_each(|(id, _)| self.app().located(id, place.clone()));
        self.settle();
        Ok(())
    }

    /// What plays goes on with the app's clock, and what the app asks for is noted.
    fn follow_sounds(&mut self) {
        let now = self.app().now();
        let mut by = (now - std::mem::replace(&mut self.sounded, now)).max(0.0);
        loop {
            self.held.retain(|k| self.playing.iter().any(|p| p.key == *k) || self.fed.iter().any(|f| f.1 == *k));
            let mut keys: Vec<String> = self.held.clone();
            let mut over = Vec::new();
            let mut spent: Vec<(String, f64)> = Vec::new();
            for p in &mut self.playing {
                if keys.contains(&p.key) {
                    continue;
                }
                // What one left of the time is for the next with its key.
                let at = spent.iter().position(|s| s.0 == p.key).unwrap_or_else(|| {
                    spent.push((p.key.clone(), by));
                    spent.len() - 1
                });
                let used = p.left.min(spent[at].1);
                (p.left, spent[at].1) = (p.left - used, spent[at].1 - used);
                if p.left > 1e-9 {
                    keys.push(p.key.clone());
                } else {
                    over.push(p.id);
                }
            }
            for (id, key, live) in &self.fed {
                if !self.held.contains(key) {
                    live.pass(by);
                }
                if live.is_over() {
                    over.push(*id);
                }
            }
            self.fed.retain(|f| !over.contains(&f.0));
            by = 0.0;
            self.playing.retain(|p| !over.contains(&p.id));
            for id in &over {
                self.app().sound_told(*id, SoundTold::Played);
            }
            let asked = self.app().take_sounds();
            if asked.is_empty() && over.is_empty() {
                return;
            }
            for what in asked {
                match what {
                    SoundDo::Play(id, key, sound) => {
                        self.playing.push(Playing { id, key: key.clone(), left: sound.seconds().max(1e-6) });
                        self.played.push((key, sound));
                    }
                    SoundDo::PlayLive(id, key, live) => self.fed.push((id, key, live)),
                    SoundDo::Listen(id, key, _) => {
                        let heard = if self.microphone { Heard::Started } else { Heard::Refused };
                        if self.microphone {
                            self.listening.push((id, key));
                        }
                        self.app().sound_told(id, SoundTold::Heard(heard));
                    }
                    SoundDo::Stop(key) => {
                        self.playing.retain(|p| p.key != key);
                        self.fed.retain(|f| f.1 != key);
                        self.listening.retain(|l| l.1 != key);
                    }
                    SoundDo::Pause(key, yes) => {
                        self.held.retain(|k| *k != key);
                        self.held.extend(yes.then_some(key));
                    }
                    SoundDo::Volume(..) => {}
                }
            }
        }
    }

    /// A window comes to the front, and the app is told when it was hidden.
    fn come(&mut self, i: usize) {
        self.on = i;
        let key = &self.windows[i].0;
        let before = self.hidden.len();
        self.hidden.retain(|k| k != key);
        if self.hidden.len() < before {
            self.app().came_back();
        }
    }

    /// The user puts the window in front somewhere else, or makes it larger or smaller.
    pub fn place(&mut self, place: everglass_core::Place) {
        let env = self.app().env().in_window(place.size);
        self.app().set_env(env);
        self.app().placed(place);
        self.settle();
    }

    /// The user closes the window in front. False when that ends the app.
    fn close(&mut self) -> bool {
        let key = self.windows[self.on].0.clone();
        if key.is_empty() {
            return !self.app().ask_close();
        }
        self.app().close_window(&key);
        true
    }

    /// What was asked to be read aloud, and `None` where that was ended. Nothing is really said.
    pub fn said(&self) -> &[Option<String>] {
        &self.said
    }

    /// What was looked up in the system's dictionary. Nothing is really shown.
    pub fn looked_up(&self) -> &[String] {
        &self.looked_up
    }

    /// Web addresses the app asked to open. Nothing is really opened.
    pub fn opened(&self) -> &[String] {
        &self.opened
    }

    fn effects(&mut self) {
        if let Some(t) = self.app().take_copied() {
            (self.copied, self.picture_copied) = (t, None);
        }
        if let Some(i) = self.app().take_copied_image() {
            self.picture_copied = Some(i);
        }
        let (opened, notices) = (self.app().take_opened(), self.app().take_notices());
        self.opened.extend(opened);
        self.notices.extend(notices);
        for i in 0..self.windows.len() {
            let key = self.windows[i].0.clone();
            match self.app().take_shown(&key) {
                Some(true) => self.come(i),
                Some(false) if !self.hidden.contains(&key) => self.hidden.push(key),
                _ => {}
            }
        }
        let told = self.app().take_web();
        self.pages.extend(told.into_iter().map(|(_, what)| what));
        let (said, words) = (self.app().take_said(), self.app().take_looked_up());
        self.said.extend(said);
        self.looked_up.extend(words);
        for what in self.app().take_does() {
            match what {
                Does::CloseWindow => self.ended |= !self.close(),
                Does::Quit => self.ended |= self.app().ask_quit(),
                what => self.does.push(what),
            }
        }
        if self.app().take_paste_request() {
            let things = self.app().takes_things();
            match self.picture_copied.clone().filter(|_| things) {
                Some(i) => self.app().handle(Input::PasteThing(Pasted::Picture(i))),
                None => {
                    let words = self.copied.clone();
                    self.app().handle(Input::Paste(words));
                }
            }
        }
        self.follow_sounds();
        self.look_up();
        self.follow_windows();
    }

    fn look_up(&mut self) {
        let Some(meant) = &mut self.dictionary else { return };
        let app = &mut *self.windows[self.on].1;
        app.set_spelling(true);
        for ask in app.take_spelling() {
            let found = match &ask {
                SpellAsk::Text { text, language } => {
                    spelled_words(text).into_iter().filter(|w| meant(w, language).is_some()).map(str::to_owned).collect()
                }
                SpellAsk::Word { word, language } => meant(word, language).unwrap_or_default(),
                SpellAsk::Learn { .. } => Vec::new(),
            };
            app.learn_spelling(ask, found);
        }
    }

    /// Opens and closes windows as the app says. A new one comes to the front.
    fn follow_windows(&mut self) {
        let wanted = self.windows[0].1.windows();
        let front = self.windows[self.on].0.clone();
        self.windows.retain(|(k, _)| k.is_empty() || wanted.iter().any(|w| w.key == *k));
        self.hidden.retain(|h| self.windows.iter().any(|(k, _)| k == h));
        self.on = self.windows.iter().position(|w| w.0 == front).unwrap_or(0);
        for w in wanted {
            if self.windows.iter().all(|(k, _)| *k != w.key) {
                let env = self.windows[0].1.env().in_window(w.size);
                let mut window = self.windows[0].1.open_window(&w.key, env);
                window.be_patient(true);
                self.windows.push((w.key, window));
                self.on = self.windows.len() - 1;
            }
        }
    }

    /// The keys of the open windows; the first has none.
    pub fn windows(&self) -> Vec<&str> {
        self.windows.iter().map(|w| w.0.as_str()).collect()
    }

    /// Notifications the app sent. The system never sees them.
    pub fn notices(&self) -> &[Notice] {
        &self.notices
    }

    /// Presses the latest notification with this title. The window comes to the front, as it would.
    pub fn press_notice(&mut self, title: &str) -> Result<(), String> {
        let sent = self.notices.iter().rev().find(|n| n.title == title);
        let number = sent.ok_or_else(|| format!("There is no notification {title:?}."))?.number;
        let number = number.ok_or_else(|| format!("The app doesn't listen to the notification {title:?}: cx.notify_then does."))?;
        self.app().notice_pressed(number);
        self.hidden.retain(|key| !key.is_empty());
        self.settle();
        Ok(())
    }

    /// Waits until nothing moves and background work is back, for at most ten seconds of each.
    pub fn settle(&mut self) {
        let start = Instant::now();
        let until = self.app().now() + 10.0;
        loop {
            self.effects();
            // Counted first: a task that ends after the look at its messages has one that wasn't seen.
            let tasks = self.app().tasks();
            let news = self.app().poll();
            if self.app().animating() && self.app().now() < until {
                let next = self.app().now() + FRAME;
                self.app().tick(next);
                self.shoot(false);
            } else if tasks > 0 && start.elapsed() < Duration::from_secs(10) {
                std::thread::sleep(Duration::from_millis(1));
            } else if !news {
                return;
            }
        }
    }

    /// Lets time pass: timers go off and springs move, frame by frame.
    pub fn wait(&mut self, seconds: f64) {
        let until = self.app().now() + seconds.max(0.0);
        while self.app().now() < until {
            let next = (self.app().now() + FRAME).min(until);
            // Another program needs real time for its answer.
            if self.app().shows_live() {
                std::thread::sleep(Duration::from_secs_f64(next - self.app().now()));
            }
            self.app().tick(next);
            self.app().poll();
            self.effects();
            self.shoot(false);
        }
    }

    /// Begins a moving picture of everything that is done from now on. Secrets are covered, and a ring shows the pointer.
    pub fn film(&mut self) {
        self.clip = Some(clip::Clip::default());
        self.shoot(true);
    }

    /// Ends the moving picture that [`film`](Self::film) began: the bytes of a PNG that moves, which browsers show.
    pub fn clip(&mut self) -> Option<Vec<u8>> {
        self.shoot(true);
        self.clip.take().map(|c| c.bytes())
    }

    fn shoot(&mut self, now: bool) {
        let Some(mut c) = self.clip.take() else { return };
        let (at, scale) = (self.app().now(), self.app().env().scale);
        if now || c.due(at) {
            let (picture, pointer) = (self.picture(), self.app().pointer_at());
            c.add(at, picture, pointer, scale);
            if now {
                c.rest();
            }
        }
        self.clip = Some(c);
    }

    /// Finds one element.
    ///
    /// `@k3f9ab` is a reference from a snapshot, `#save` a key, `"Save"` a name, `button "Save"` a role and a name, and
    /// `button` a role alone. A name may be a part of the whole one when only one element has it.
    pub fn find(&mut self, selector: &str) -> Result<NodeInfo, String> {
        let nodes = self.app().nodes();
        let s = selector.trim();
        let (kind, name) = match s.split_once('"') {
            Some((kind, rest)) => (kind.trim(), Some(rest.strip_suffix('"').unwrap_or(rest))),
            None => (s, None),
        };
        let test = |n: &&NodeInfo| {
            if let Some(key) = kind.strip_prefix('#') {
                n.key.as_deref() == Some(key)
            } else if kind.starts_with('@') {
                n.reference() == kind
            } else {
                kind.is_empty() || role(n) == kind
            }
        };
        let of_kind: Vec<&NodeInfo> = nodes.iter().filter(test).collect();
        let mut found: Vec<&NodeInfo> = match name {
            None => of_kind,
            Some(name) => {
                let exact: Vec<_> = of_kind.iter().filter(|n| n.name == name).copied().collect();
                let part = || of_kind.iter().filter(|n| n.name.to_lowercase().contains(&name.to_lowercase())).copied().collect();
                if exact.is_empty() { part() } else { exact }
            }
        };
        // The words in a button are found as the button.
        if found.len() > 1 && kind.is_empty() {
            let among: HashSet<u64> = found.iter().filter(|b| b.pressable || b.carries).map(|b| b.id).collect();
            let above = parents(&nodes);
            found.retain(|n| !within(&above, n, &among));
        }
        match found.as_slice() {
            [one] => Ok((*one).clone()),
            [] => {
                let mut near: Vec<String> = nodes.iter().filter(|n| n.pressable || n.takes_text).map(|n| format!("  {n}")).collect();
                near.truncate(20);
                Err(format!("Nothing matches {s}. What can be used:\n{}", near.join("\n")))
            }
            many => {
                let list: Vec<String> = many.iter().take(10).map(|n| format!("  {n}")).collect();
                Err(format!("{} elements match {s}. Use one of these references:\n{}", many.len(), list.join("\n")))
            }
        }
    }

    /// Brings an element into sight and gives a point a press on it would reach.
    fn reach(&mut self, selector: &str) -> Result<(NodeInfo, Point), String> {
        let id = self.find(selector)?.id;
        self.app().reveal(id);
        self.settle();
        let nodes = self.app().nodes();
        let n = nodes.iter().find(|n| n.id == id).ok_or("It went away while it was brought into sight.")?.clone();
        if n.visible.area() <= 0.0 {
            return Err(format!("{n} can't be seen, and scrolling doesn't bring it into sight."));
        }
        let v = n.visible;
        let spots = [(0.5, 0.5), (0.1, 0.5), (0.9, 0.5), (0.5, 0.1), (0.5, 0.9)];
        for (x, y) in spots {
            let at = Point::new(v.x0 + v.width() * x, v.y0 + v.height() * y);
            // A press on something inside it counts, unless that takes the press for itself.
            let under = self.app().under(at);
            let first = under.iter().find(|u| **u == id || nodes.iter().any(|k| k.id == **u && (k.pressable || k.takes_text)));
            if first == Some(&id) || !n.pressable && under.contains(&id) {
                return Ok((n, at));
            }
        }
        let over = self.app().under(v.center());
        let over = over.first().and_then(|u| nodes.iter().find(|k| k.id == *u));
        Err(format!("{n} is covered by {}.", over.map_or("nothing that can be pressed".into(), ToString::to_string)))
    }

    fn press_at(&mut self, at: Point, clicks: u8) {
        self.app().handle(Input::Move(at));
        self.app().handle(Input::Down { at, clicks, mods: Mods::default() });
        self.app().handle(Input::Up(at));
        self.settle();
    }

    /// Presses an element, as a person would.
    pub fn click(&mut self, selector: &str) -> Result<(), String> {
        self.run(Step::Click(selector.into()))
    }
    /// Replaces the text of a field.
    pub fn fill(&mut self, selector: &str, text: &str) -> Result<(), String> {
        self.run(Step::Fill(selector.into(), text.into()))
    }
    /// Types where the keyboard is.
    pub fn type_text(&mut self, text: &str) -> Result<(), String> {
        self.run(Step::Type(text.into()))
    }
    /// Presses a key, such as `enter` or `primary+shift+k`.
    pub fn key(&mut self, key: &str) -> Result<(), String> {
        self.run(Step::Key(key.into()))
    }
    /// Scrolls the box an element is, or is in, down by so many pixels; up when negative.
    pub fn scroll(&mut self, selector: &str, by: f64) -> Result<(), String> {
        self.run(Step::Scroll(selector.into(), by))
    }
    /// Puts the app in a situation: `size 375x812`, `dark`, `touch`, `text 1.5`, `pseudo`, `rtl`, and `no dark`.
    pub fn set(&mut self, situation: &str) -> Result<(), String> {
        self.run(Step::Set(situation.into()))
    }

    /// Does a step written as a line, such as `drag #handle 40 0`.
    pub fn step(&mut self, line: &str) -> Result<(), String> {
        self.run(Step::parse(line)?)
    }

    /// Does the steps of a recording, one a line. Lines that start with `//` are notes.
    pub fn replay(&mut self, lines: &str) -> Result<(), String> {
        let steps = lines.lines().map(str::trim).enumerate().filter(|(_, l)| !l.is_empty() && !l.starts_with("//"));
        for (i, line) in steps {
            self.step(line).map_err(|e| format!("Line {}: {e}", i + 1))?;
        }
        Ok(())
    }

    /// The app, to go on with in a window. Only when no other window of it is open.
    pub fn into_app(mut self) -> Box<dyn Drive> {
        self.windows.swap_remove(0).1
    }

    /// Does a step, and remembers it when it worked.
    pub fn run(&mut self, step: Step) -> Result<(), String> {
        // No one can press what isn't there. What comes from the menus, the tray and other apps still does.
        let beside = matches!(
            step,
            Step::Wait(_)
                | Step::Until(_)
                | Step::Set(_)
                | Step::Files(_)
                | Step::Choose(_)
                | Step::Tray(_)
                | Step::Global(_)
                | Step::Open(_)
                | Step::Window(_)
                | Step::Quit
                | Step::Show
        );
        if self.hidden.contains(&self.windows[self.on].0) && !beside {
            return Err("The window is hidden. Bring it back with show, or as the app does.".into());
        }
        match &step {
            Step::Click(s) => {
                let (n, at) = self.reach(s)?;
                if n.disabled {
                    return Err(format!("{n} is disabled."));
                }
                self.press_at(at, 1);
            }
            Step::ClickWith(mods, s) => {
                let (n, at) = self.reach(s)?;
                if n.disabled {
                    return Err(format!("{n} is disabled."));
                }
                self.app().handle(Input::Move(at));
                self.app().handle(Input::Down { at, clicks: 1, mods: *mods });
                self.app().handle(Input::Up(at));
            }
            Step::RightClick(s) => {
                let (_, at) = self.reach(s)?;
                self.app().handle(Input::Move(at));
                self.app().handle(Input::Context(at));
                self.app().handle(Input::ContextUp(at));
            }
            Step::MiddleClick(s) => {
                let (_, at) = self.reach(s)?;
                self.app().handle(Input::Move(at));
                self.app().handle(Input::Middle { at, down: true });
                self.app().handle(Input::Middle { at, down: false });
            }
            Step::DoubleClick(s) => {
                let (n, at) = self.reach(s)?;
                if n.disabled {
                    return Err(format!("{n} is disabled."));
                }
                self.press_at(at, 1);
                self.press_at(at, 2);
            }
            Step::Hover(s) => {
                let (_, at) = self.reach(s)?;
                self.app().handle(Input::Move(at));
            }
            Step::Point(s, x, y) | Step::ClickAt(s, x, y) => {
                let (n, _) = self.reach(s)?;
                if n.disabled && matches!(step, Step::ClickAt(..)) {
                    return Err(format!("{n} is disabled."));
                }
                let at = n.rect.origin() + Vec2::new(*x, *y);
                if !n.visible.contains(at) || !self.app().under(at).contains(&n.id) {
                    return Err(format!("{x} {y} is not a place of {n} that can be reached."));
                }
                if matches!(step, Step::ClickAt(..)) {
                    self.press_at(at, 1);
                } else {
                    self.app().handle(Input::Move(at));
                }
            }
            Step::Drag(s, x, y) => {
                let (_, at) = self.reach(s)?;
                self.app().handle(Input::Move(at));
                self.app().handle(Input::Down { at, clicks: 1, mods: Mods::default() });
                for k in 1..=10 {
                    let to = at + Vec2::new(*x, *y) * (f64::from(k) / 10.0);
                    self.app().handle(Input::Move(to));
                }
                self.app().handle(Input::Up(at + Vec2::new(*x, *y)));
            }
            Step::Carry(s, place, to) => self.carry(s, *place, to)?,
            Step::Put(s, v) => {
                let n = self.find(s)?;
                let r = n.range.ok_or_else(|| format!("{n} has no number to set."))?;
                if !(r.min..=r.max).contains(v) || n.disabled {
                    return Err(format!("{n} can't be set to {v}."));
                }
                self.app().set_value(n.id, *v);
            }
            Step::Drop(s, files) => {
                let (_, at) = self.reach(s)?;
                self.app().handle(Input::Drop { at: Some(at), files: files.iter().map(Into::into).collect() });
            }
            Step::Over(Some(s)) => {
                let (_, at) = self.reach(s)?;
                self.app().handle(Input::Over(Some(at)));
            }
            Step::Over(None) => self.app().handle(Input::OverEnd),
            Step::PasteFiles(files) => self.paste(Pasted::Files(files.iter().map(Into::into).collect()))?,
            Step::PastePicture(file) => {
                let bytes = std::fs::read(file).map_err(|e| format!("Can't read {file}: {e}."))?;
                self.paste(Pasted::Picture(Image::decode(&bytes)?))?;
            }
            Step::Hear(key, file) => {
                let bytes = std::fs::read(file).map_err(|e| format!("Can't read {file}: {e}."))?;
                let sound = Sound::wav(&bytes).ok_or_else(|| format!("{file} is no WAV file, or a compressed one."))?;
                self.hear(key, &sound)?;
            }
            Step::Locate(place) => self.locate(place.clone())?,
            Step::Notification(title) => self.press_notice(title)?,
            Step::Files(files) => {
                if self.app().asked_files().is_none() {
                    return Err("The app isn't asking for files.".into());
                }
                self.app().answer_files(files.iter().map(Into::into).collect());
            }
            Step::Choose(path) => {
                let n = choice(&self.app().menus(), path)?;
                if let Some(input) = self.app().choose(n) {
                    self.app().handle(input);
                }
            }
            Step::Tray(path) => {
                let menu = self.app().tray().ok_or("The app has no tray icon.")?.menu;
                let path = format!("{} > {path}", menu.title);
                let n = choice(&[menu], &path)?;
                self.app().choose_tray(n);
            }
            Step::Show => {
                // The one in front, or else the first that is away.
                let front = &self.windows[self.on].0;
                let key = self.hidden.iter().find(|k| *k == front).or(self.hidden.first()).ok_or("The window isn't hidden.")?;
                let i = self.windows.iter().position(|w| w.0 == *key).unwrap_or(0);
                self.come(i);
            }
            Step::Alt => self.app().handle(Input::Alt),
            Step::Quit => {
                if self.app().ask_quit() {
                    return Err("The app would end here, without asking anything.".into());
                }
            }
            Step::Window(key) => {
                let key = if key == "main" { "" } else { key };
                self.on = self
                    .windows
                    .iter()
                    .position(|w| w.0 == key)
                    .ok_or_else(|| format!("There is no window {key}. Open: main {}", self.windows().join(" ")))?;
            }
            Step::Close => {
                if !self.close() {
                    return Err("The app would end here, without asking anything.".into());
                }
            }
            Step::Fill(s, text) => {
                let (n, at) = self.reach(s)?;
                if n.live {
                    return Err(format!("{n} is the picture of another program. Press a field in it with click-at, then type."));
                }
                if n.value.is_none() || n.disabled {
                    return Err(format!("{n} can't be typed in."));
                }
                self.press_at(at, 1);
                self.stroke("primary+a")?;
                self.stroke("backspace")?;
                self.app().handle(Input::Text(text.clone()));
            }
            Step::Type(text) => {
                if !self.app().nodes().iter().any(|n| n.focused && n.takes_text) {
                    return Err("The keyboard isn't in a field. Click one first, or fill it.".into());
                }
                if self.app().takes_keys() {
                    text.chars().for_each(|c| self.write_live(c));
                } else {
                    self.app().handle(Input::Text(text.clone()));
                }
            }
            Step::Key(k) => self.stroke(k)?,
            Step::Scroll(s, by) => {
                let n = self.find(s)?;
                let nodes = self.app().nodes();
                let mut at = Some(&n);
                while at.is_some_and(|n| n.scroll.is_none() && !n.live) {
                    at = at.and_then(|n| nodes.iter().find(|p| Some(p.id) == n.parent));
                }
                let target = at.ok_or_else(|| format!("{n} isn't in anything that scrolls."))?;
                self.app().handle(Input::Wheel { at: target.visible.center(), by: Vec2::new(0.0, *by), unit: WheelUnit::Pixels });
            }
            Step::Row(s, row) => {
                let n = self.find(s)?;
                if !self.app().reveal_row(n.id, row - 1) {
                    return Err(format!("{n} has no row {row}."));
                }
            }
            Step::Global(keys) => {
                let all = self.app().global_keys();
                if !all.contains(keys) {
                    return Err(if all.is_empty() {
                        "The app has no keys that work everywhere.".into()
                    } else {
                        format!("The keys that work everywhere are {}.", all.join(", "))
                    });
                }
                self.app().handle(Input::Global(keys.clone()));
            }
            Step::Open(words) => {
                if self.app().one_copy().is_none() {
                    return Err("Another copy of this app would run beside it.".into());
                }
                self.app().handle(Input::Opened(words.clone()));
                self.come(0);
            }
            Step::Wait(s) => self.wait(*s),
            Step::Zoom(s, by) => {
                let (n, at) = self.reach(s)?;
                if !self.app().zooms(at) {
                    return Err(format!("{n} doesn't zoom."));
                }
                self.app().handle(Input::Zoom { at, by: *by });
            }
            Step::Until(s) => {
                let start = Instant::now();
                while let Err(e) = self.find(s) {
                    if start.elapsed() > Duration::from_secs(10) {
                        return Err(format!("Waited ten seconds. {e}"));
                    }
                    std::thread::sleep(Duration::from_secs_f64(FRAME));
                    self.wait(FRAME);
                }
            }
            Step::Set(what) => {
                let env = situation(self.app().env(), what)?;
                let resized = (env.size != self.app().env().size).then_some(env.size);
                self.app().set_env(env);
                if let Some(size) = resized {
                    self.app().placed(everglass_core::Place { at: None, size, maximized: false });
                }
            }
        }
        if !matches!(step, Step::Wait(_)) {
            self.settle();
        }
        self.shoot(true);
        self.steps.push(step);
        Ok(())
    }

    /// Picks something up and lets it go, with the pointer, where a person could.
    fn carry(&mut self, what: &str, place: Place, to: &str) -> Result<(), String> {
        let target = self.find(to)?;
        let (n, at) = self.reach(what)?;
        self.app().handle(Input::Move(at));
        self.app().handle(Input::Down { at, clicks: 1, mods: Mods::default() });
        self.app().handle(Input::Move(at + Vec2::new(4.0, 4.0)));
        if self.app().carrying().is_none_or(|c| c.0 != n.id) {
            self.app().handle(Input::Up(at));
            return Err(format!("{n} can't be carried."));
        }
        self.app().reveal(target.id);
        let across = [0.5, 0.1, 0.9, 0.3, 0.7];
        let down: &[f64] = match place {
            Place::On => &[0.5, 0.9, 0.1, 0.7, 0.3, 0.97, 0.03],
            Place::Above => &[0.25, 0.1],
            Place::Below => &[0.75, 0.9],
        };
        for (y, x) in down.iter().flat_map(|y| across.iter().map(move |x| (*y, *x))) {
            // Things may make room while it is held over them.
            let Some(t) = self.app().nodes().into_iter().find(|t| t.id == target.id) else { break };
            let to = Point::new(t.rect.x0 + t.rect.width() * x, t.rect.y0 + t.rect.height() * y);
            if t.visible.contains(to) {
                self.app().handle(Input::Move(to));
                if self.app().carrying().is_some_and(|c| c.1 == Some(t.id)) {
                    self.app().handle(Input::Up(to));
                    return Ok(());
                }
            }
        }
        self.app().handle(Input::Key { key: Key::Escape, mods: Mods::default() });
        self.app().handle(Input::Up(at));
        Err(format!("{target} doesn't take {n}, or is covered."))
    }

    fn paste(&mut self, what: Pasted) -> Result<(), String> {
        if !self.app().takes_things() {
            return Err("Nothing takes files or pictures where the keyboard is. Click where they go first.".into());
        }
        self.app().handle(Input::PasteThing(what));
        Ok(())
    }

    /// A letter for the picture of another program: the key goes down, writes, and is let go.
    fn write_live(&mut self, c: char) {
        let key = match c {
            '\n' => Key::Enter,
            '\t' => Key::Tab,
            c => Key::Char(c.to_lowercase().next().unwrap_or(c)),
        };
        let mods = Mods { shift: c.is_uppercase(), ..Mods::default() };
        self.app().handle(Input::Key { key: key.clone(), mods });
        if !c.is_control() {
            self.app().handle(Input::Text(c.into()));
        }
        self.app().handle(Input::KeyUp { key, mods });
    }

    fn stroke(&mut self, key: &str) -> Result<(), String> {
        let (key, mods) = Key::parse(key).ok_or_else(|| format!("{key} isn't a key. Write it like enter, a or primary+shift+k."))?;
        // As on a keyboard: a plain letter types, one with Command or Control doesn't.
        let types = !mods.ctrl && !mods.meta && !mods.alt;
        let in_field = self.app().nodes().iter().any(|n| n.focused && n.takes_text);
        match key {
            Key::Char(c) if types && self.app().takes_keys() => {
                let upper = if mods.shift { c.to_uppercase().next() } else { None };
                self.write_live(upper.unwrap_or(c));
            }
            Key::Char(c) if types && in_field => {
                let text = if mods.shift { c.to_uppercase().to_string() } else { c.to_string() };
                self.app().handle(Input::Text(text));
            }
            key => {
                self.app().handle(Input::Key { key: key.clone(), mods });
                self.app().handle(Input::KeyUp { key, mods });
            }
        }
        self.settle();
        Ok(())
    }

    /// The screen as text: what is on it, what it is called and where it is.
    pub fn look(&mut self) -> String {
        let nodes = self.app().nodes();
        let env = self.app().env().clone();
        let mut out = format!("window {:.0}x{:.0}{}\n", env.size.width, env.size.height, if env.theme.dark { " dark" } else { "" });
        if self.windows.len() > 1 {
            let names = self.windows.iter().enumerate().map(|(i, w)| {
                let name = if w.0.is_empty() { "main" } else { &w.0 };
                if i == self.on { format!("[{name}]") } else { name.to_owned() }
            });
            out.push_str(&format!("windows {}\n", names.collect::<Vec<_>>().join(" ")));
        }
        for key in &self.hidden {
            let name = if key.is_empty() { "the first window" } else { &format!("the window {key}") };
            out.push_str(&format!("{name} is hidden. Bring it back with show, or as the app does\n"));
        }
        if let Some(a) = self.app().asked_files() {
            out.push_str(&format!("the app asks for files: {:?} {:?}. Answer with files path, path (nothing cancels)\n", a.what, a.title));
        }
        if let Some(n) = self.notices.iter().rev().find(|n| n.number.is_some()) {
            out.push_str(&format!("the app sent a notification: {:?} {:?}. Press it with notification {}\n", n.title, n.body, n.title));
        }
        for (_, key) in self.app().locating() {
            out.push_str(&format!("the app asks where the user is: {key}. Answer with locate 52.52 13.4, or locate refused\n"));
        }
        for s in self.app().sounds() {
            let what = if s.listens { "listens" } else { "plays a sound" };
            out.push_str(&format!("the app {what}{}: {}\n", if s.paused { ", held" } else { "" }, s.key));
        }
        let menus = self.app().menus();
        if !menus.is_empty() {
            let mut lines = Vec::new();
            menus.iter().for_each(|m| menu_lines(m, "", &mut lines));
            out.push_str(&format!("menus {}\n", lines.join(" · ")));
        }
        if let Some(t) = self.app().tray() {
            let mut lines = Vec::new();
            menu_lines(&t.menu, "", &mut lines);
            let lines: Vec<&str> = lines.iter().map(|l| l.strip_prefix(&format!("{} > ", t.menu.title)).unwrap_or(l)).collect();
            out.push_str(&format!("tray {:?} {}\n", t.tooltip, lines.join(" · ")));
        }
        if let Some(b) = self.app().badge() {
            out.push_str(&format!("badge {b:?}\n"));
        }
        let mut depths: HashMap<u64, usize> = HashMap::new();
        let used: HashSet<u64> = nodes.iter().filter(|b| b.pressable || b.carries).map(|b| b.id).collect();
        let parents = parents(&nodes);
        for n in nodes.iter().skip(1) {
            let above = n.parent.and_then(|p| depths.get(&p)).copied().unwrap_or(0);
            // The words of something that is named by them, and boxes that only arrange, say nothing new.
            let named = n.role == Role::Label && within(&parents, n, &used);
            let quiet = n.role == Role::GenericContainer && n.key.is_none() && n.name.is_empty();
            if named || quiet {
                depths.insert(n.id, above);
                continue;
            }
            out.push_str(&format!("{}{n}\n", "  ".repeat(above + 1)));
            depths.insert(n.id, above + 1);
        }
        self.seen = nodes;
        out
    }

    /// What is different since the last [`look`](Self::look) or `changes`.
    pub fn changes(&mut self) -> Vec<Change> {
        let now = self.app().nodes();
        let changes = Change::between(&self.seen, &now);
        self.seen = now;
        changes
    }

    /// A picture of the app, with secrets covered.
    pub fn picture(&mut self) -> Picture {
        everglass_paint::picture(self.app(), PaintMode::Shared)
    }

    /// A picture of the screen, as the bytes of a PNG file.
    pub fn png(&mut self) -> Vec<u8> {
        png(&self.picture())
    }

    /// Problems on the screen as it is.
    pub fn audit(&mut self) -> Vec<Finding> {
        self.app().audit()
    }

    /// Problems on this screen on a phone, a tablet and a computer, each also dark, with large text, translated, and
    /// written right to left. The app is then put back as it was.
    pub fn audit_everywhere(&mut self) -> Vec<Everywhere> {
        let mut out: Vec<Everywhere> = Vec::new();
        self.everywhere(|s, _, name| {
            for finding in s.app().audit() {
                match out.iter_mut().find(|e| e.finding.rule == finding.rule && e.finding.source == finding.source) {
                    Some(e) if e.situations.iter().any(|s| s == name) => {}
                    Some(e) => e.situations.push(name.to_owned()),
                    None => out.push(Everywhere { finding, situations: vec![name.to_owned()] }),
                }
            }
        });
        out
    }

    /// One picture of this screen in every situation that [`audit_everywhere`](Self::audit_everywhere) looks at, side by
    /// side at half their size, each with how many problems were found there. Secrets are covered. The app is then put
    /// back as it was.
    pub fn overview(&mut self) -> Picture {
        let mut rows: Vec<Vec<sheet::Shot>> = Vec::new();
        let scale = self.app().env().scale;
        self.everywhere(|s, first, name| {
            // What moves because of the change has arrived.
            s.settle();
            if first {
                rows.push(Vec::new());
            }
            let shot = sheet::Shot { name: name.to_owned(), problems: s.app().audit().len(), picture: s.picture() };
            rows.last_mut().expect("the first of a device made a row").push(shot);
        });
        sheet::sheet(rows, scale)
    }

    /// Puts the app into one situation after the other. `see` is told whether a situation is the first of its device.
    fn everywhere(&mut self, mut see: impl FnMut(&mut Self, bool, &str)) {
        let was = self.app().env().clone();
        for (place, size, touch) in
            [("phone", (375.0, 812.0), true), ("tablet", (820.0, 1180.0), true), ("computer", (1280.0, 800.0), false)]
        {
            for how in ["", "dark", "text 1.5", "pseudo", "rtl"] {
                let plain = Env {
                    size: Size::new(size.0, size.1),
                    touch,
                    dark: false,
                    text_scale: 1.0,
                    pseudo: false,
                    right_to_left: false,
                    ..was.clone()
                };
                let env = if how.is_empty() { plain } else { situation(&plain, how).expect("a situation from the list above") };
                self.app().set_env(env);
                see(self, how.is_empty(), &if how.is_empty() { place.to_owned() } else { format!("{place} {how}") });
            }
        }
        self.app().set_env(was);
        self.settle();
    }

    /// What is at a point of the picture, from the front back, with the code that made it.
    pub fn at(&mut self, x: f64, y: f64) -> Vec<NodeInfo> {
        let under = self.app().under(Point::new(x, y));
        let nodes = self.app().nodes();
        under.iter().filter_map(|u| nodes.iter().find(|n| n.id == *u).cloned()).collect()
    }

    /// The steps that worked so far.
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// The steps so far as a test, to keep what was just tried by hand.
    pub fn as_test(&mut self, name: &str) -> String {
        let mut lines =
            vec!["#[test]".to_owned(), format!("fn {name}() {{"), "    let mut s = everglass::test(App::default());".to_owned()];
        lines.extend(self.steps.iter().map(|s| format!("    {};", s.as_rust())));
        // What can be seen at the end is what the test holds on to.
        for n in self.app().nodes().iter().filter(|n| n.value.as_ref().is_some_and(|v| !v.is_empty() && v != "[secret]")).take(5) {
            let who = n.key.as_ref().map_or_else(|| format!("{} {:?}", role(n), n.name), |k| format!("#{k}"));
            lines.push(format!(
                "    assert_eq!(s.find({who:?}).unwrap().value.as_deref(), Some({:?}));",
                n.value.clone().unwrap_or_default()
            ));
        }
        lines.push("}".into());
        lines.join("\n")
    }
}

fn menu_lines(m: &Menu<usize>, above: &str, out: &mut Vec<String>) {
    let path = format!("{above}{} > ", m.title);
    for i in &m.items {
        match i {
            Item::Choice { label, enabled, .. } => out.push(format!("{path}{label}{}", if *enabled { "" } else { " (disabled)" })),
            Item::More(m) => menu_lines(m, &path, out),
            // In numbered menus these are choices.
            Item::Line | Item::Does { .. } => {}
        }
    }
}

/// The number of the menu item at `File > Export > PNG`.
fn choice(menus: &[Menu<usize>], path: &str) -> Result<usize, String> {
    let parts: Vec<&str> = path.split('>').map(str::trim).collect();
    let missing = || {
        let mut all = Vec::new();
        menus.iter().for_each(|m| menu_lines(m, "", &mut all));
        format!("There is no menu item {path}. There are: {}", all.join(" · "))
    };
    let [first, middle @ .., last] = parts.as_slice() else { return Err(missing()) };
    let mut menu = menus.iter().find(|m| m.title == *first).ok_or_else(missing)?;
    for p in middle {
        let inner = menu.items.iter().find_map(|i| if let Item::More(m) = i { (m.title == *p).then_some(m) } else { None });
        menu = inner.ok_or_else(missing)?;
    }
    for i in &menu.items {
        if let Item::Choice { label, message, enabled, .. } = i
            && label == last
        {
            return if *enabled { Ok(*message) } else { Err(format!("{path} is disabled.")) };
        }
    }
    Err(missing())
}

/// The shortest way to say which element this is.
pub(crate) fn selector(nodes: &[NodeInfo], n: &NodeInfo) -> String {
    if let Some(k) = n.key.as_ref().filter(|k| nodes.iter().filter(|o| o.key.as_ref() == Some(k)).count() == 1) {
        return format!("#{k}");
    }
    let same = nodes.iter().filter(|o| o.role == n.role && o.name == n.name).count();
    if same == 1 && !n.name.is_empty() && !n.name.contains(['"', '\n']) {
        return format!("{} \"{}\"", role(n), n.name);
    }
    n.reference()
}

/// `TextInput` as `text-input`, as snapshots write it.
fn role(n: &NodeInfo) -> String {
    n.to_string().split([' ', '"']).next().unwrap_or_default().to_owned()
}

/// What each element is in.
fn parents(nodes: &[NodeInfo]) -> HashMap<u64, u64> {
    nodes.iter().filter_map(|n| Some((n.id, n.parent?))).collect()
}

/// Whether it is in one of these.
fn within(parents: &HashMap<u64, u64>, n: &NodeInfo, these: &HashSet<u64>) -> bool {
    std::iter::successors(n.parent, |p| parents.get(p).copied()).any(|p| these.contains(&p))
}

/// `env` changed by words such as `size 375x812, dark, no touch`.
pub fn situation(env: &Env, words: &str) -> Result<Env, String> {
    let mut env = env.clone();
    for word in words.split(',').map(str::trim).filter(|w| !w.is_empty()) {
        let (on, what) = word.strip_prefix("no ").map_or((true, word), |w| (false, w));
        let (what, value) = what.split_once(' ').unwrap_or((what, ""));
        let bad = || {
            format!(
                "{word} isn't a situation. Use size 375x812, scale 2, text 1.5, dark, language tr, touch, pseudo, rtl or still, or no dark."
            )
        };
        match what {
            "size" => {
                let (w, h) = value.split_once('x').ok_or_else(bad)?;
                let side = |s: &str| s.trim().parse::<f64>().ok().filter(|v| (1.0..=8000.0).contains(v)).ok_or_else(bad);
                env.size = Size::new(side(w)?, side(h)?);
            }
            "scale" => env.scale = value.parse().ok().filter(|v| (0.25..=4.0).contains(v)).ok_or_else(bad)?,
            "text" => env.text_scale = value.parse().ok().filter(|v| (0.5..=4.0).contains(v)).ok_or_else(bad)?,
            "dark" => env.dark = on,
            "language" if !value.is_empty() => {
                env.right_to_left = everglass_core::reads_right_to_left(value);
                env.language = value.into();
            }
            "touch" => env.touch = on,
            "hides" => env.hides = on,
            "desktop" => env.desktop = on,
            "buttons" => env.title_end = if on { Size::new(138.0, 48.0) / env.zoom } else { Size::ZERO },
            "maximized" => env.maximized = on,
            "pseudo" => env.pseudo = on,
            "rtl" => env.right_to_left = on,
            "still" => env.reduced_motion = on,
            "bars" => env.scroll_bars = on,
            _ => return Err(bad()),
        }
    }
    Ok(env)
}

/// A picture as the bytes of a PNG file.
pub fn png(p: &Picture) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, p.width.into(), p.height.into());
    e.set_color(png::ColorType::Rgba);
    // Writing to memory with the size it was made with doesn't fail.
    e.write_header().and_then(|mut w| w.write_image_data(&p.rgba)).expect("a picture of the size it says");
    out
}
