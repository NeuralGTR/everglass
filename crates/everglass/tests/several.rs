//! An app with several windows, each with a part of its own that knows nothing of the others.

use everglass::agent::Session;
use everglass::prelude::*;
use everglass::{Place, Point, Size};

/// What one window shows: a note that is written in, saved a while later, and read from files.
#[derive(Default)]
struct Note {
    words: String,
    saved: usize,
    told: Vec<String>,
}

#[derive(Clone)]
enum Do {
    Words(String),
    Save,
    Load,
    Ask,
    Speak,
    Said(String),
    Far,
    Search,
}

impl Note {
    fn update(&mut self, m: Do, cx: &mut Cx<Do>) {
        match m {
            Do::Words(w) => {
                self.words = w;
                cx.after_quiet("save", 1.0, Do::Save);
            }
            Do::Save => self.saved += 1,
            Do::Load => {
                cx.spawn(|| Do::Said("spawned".into()));
                cx.work("load", |w| {
                    w.send(Do::Said("worked".into()));
                });
                let proxy = cx.proxy();
                std::thread::spawn(move || proxy.send(Do::Said("sent".into())));
            }
            Do::Ask => cx.ask_files(FileAsk { title: "Which?".into(), ..FileAsk::default() }, |f| Do::Said(format!("{} files", f.len()))),
            Do::Speak => cx.play("voice", Sound::new(100, 1, vec![0.0; 100]), |_| Do::Said("spoken".into())),
            Do::Said(w) => self.told.push(w),
            Do::Far => cx.reveal("end"),
            Do::Search => {
                cx.insert("words", |_, _| "found".into());
                cx.focus("words");
            }
        }
    }

    fn view(&self, t: &Theme) -> El<Do> {
        let field = input(self.words.clone()).key("words").label("Words").on_input(Do::Words).p(4.0).border(1.0, t.muted);
        let rows = (0..60).map(|n| text(format!("Line {n}")).key(if n == 59 { "end".into() } else { format!("line-{n}") }));
        col()
            .p(8.0)
            .gap(4.0)
            .child(field)
            .child(ui::button(t, "Load", Do::Load))
            .child(ui::button(t, "Ask", Do::Ask))
            .child(ui::button(t, "Speak", Do::Speak))
            .child(text(format!("saved {}, told {}", self.saved, self.told.join(" "))).key("state"))
            .child(col().key("lines").h(100.0).scroll().children(rows))
    }
}

/// The app: a first window and any number of others.
#[derive(Default)]
struct Desk {
    notes: Vec<(String, Note)>,
    places: Vec<(String, Place)>,
    log: Vec<String>,
}

#[derive(Clone)]
enum Msg {
    In(String, Do),
    /// For the window where it happened.
    Here(Do),
    Open,
    Closed(String),
    Later(f64, String, bool),
    Search(String),
    Hide(String),
    Show(String),
    Key(String),
    Back,
    Tick,
    At(String, Place),
}

impl Desk {
    fn note(&mut self, key: &str, m: Do, cx: &mut Cx<Msg>) {
        let Some((_, note)) = self.notes.iter_mut().find(|n| n.0 == key) else { return };
        let of = key.to_owned();
        cx.in_window(key, |cx| cx.part(key, move |m| Msg::In(of.clone(), m), |cx| note.update(m, cx)));
    }
}

impl App for Desk {
    type Msg = Msg;
    fn start(&mut self, _: &mut Cx<Msg>) {
        self.notes.push((String::new(), Note::default()));
    }
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        let here = cx.window().map(str::to_owned);
        match m {
            Msg::In(key, m) => self.note(&key, m, cx),
            Msg::Here(m) => self.note(&here.unwrap(), m, cx),
            Msg::Open => {
                let key = format!("w{}", self.notes.len());
                self.notes.push((key.clone(), Note::default()));
                // Asked for before the window is there.
                cx.in_window(key, |cx| cx.focus("words"));
            }
            Msg::Closed(key) => {
                self.notes.retain(|n| n.0 != key);
                cx.stop_part(&key);
            }
            Msg::Later(s, key, search) => cx.after(s, if search { Msg::Search(key) } else { Msg::Tick }),
            Msg::Search(key) => self.note(&key, Do::Search, cx),
            Msg::Hide(key) => cx.in_window(key, |cx| cx.hide()),
            Msg::Show(key) => cx.in_window(key, |cx| cx.show()),
            Msg::Key(k) => self.log.push(k),
            Msg::Back => self.log.push(format!("back {}", here.unwrap())),
            Msg::Tick => self.log.push(format!("tick {here:?}")),
            Msg::At(key, p) => {
                self.places.retain(|(k, _)| *k != key);
                self.places.push((key, p));
            }
        }
    }
    fn key_in(&self, window: &str, key: &Key, mods: Mods) -> Option<Msg> {
        (mods.primary() && *key == Key::Char('j')).then(|| Msg::Key(format!("j in {window:?}")))
    }
    fn menus_in(&self, window: &str) -> Vec<Menu<Msg>> {
        let empty = self.notes.iter().any(|n| n.0 == window && n.1.words.is_empty());
        let end = Item::new("To the end", Msg::Here(Do::Far)).keys("primary+e");
        let clear = Item::new("Clear", Msg::Here(Do::Words(String::new()))).enabled(!empty);
        vec![Menu::new("Note").item(end).item(clear)]
    }
    fn closed(&self, window: &str) -> Option<Msg> {
        Some(Msg::Closed(window.into()))
    }
    fn came_back(&self) -> Option<Msg> {
        Some(Msg::Back)
    }
    fn placed(&self, window: &str, place: Place) -> Option<Msg> {
        Some(Msg::At(window.into(), place))
    }
    fn windows(&self) -> Vec<Window> {
        self.notes.iter().skip(1).map(|(k, _)| Window::new(k.clone(), k.clone(), 400.0, 400.0)).collect()
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let (t, key) = (&env.theme, env.window.clone());
        let Some((_, note)) = self.notes.iter().find(|n| n.0 == key) else { return col() };
        let of = key.clone();
        let app = row()
            .gap(4.0)
            .child(ui::button(t, "New", Msg::Open))
            .child(ui::button(t, "Search w1 soon", Msg::Later(1.0, "w1".into(), true)))
            .child(ui::button(t, "Tick soon", Msg::Later(1.0, String::new(), false)))
            .child(ui::button(t, "Hide w1", Msg::Hide("w1".into())))
            .child(ui::button(t, "Show w1", Msg::Show("w1".into())))
            .child(ui::button(t, "Show w9", Msg::Show("w9".into())));
        col().child(app).child(note.view(t).map(move |m| Msg::In(of.clone(), m))).child(text(self.log.join(", ")).key("log"))
    }
}

fn named(s: &mut Session, key: &str) -> String {
    s.find(key).unwrap().name
}

/// Two windows, with the second in front.
fn two() -> Session {
    let mut s = everglass::test(Desk::default());
    s.click("button \"New\"").unwrap();
    assert_eq!(s.windows(), ["", "w1"]);
    s
}

#[test]
fn what_a_part_starts_comes_back_to_it() {
    let mut s = two();
    s.click("button \"Load\"").unwrap();
    s.step("until \"spawned\"").unwrap();
    s.step("until \"worked\"").unwrap();
    s.step("until \"sent\"").unwrap();
    s.click("button \"Ask\"").unwrap();
    s.step("files a.png, b.png").unwrap();
    s.click("button \"Speak\"").unwrap();
    assert!(s.look().contains("the app plays a sound: w1/voice"), "{}", s.look());
    s.wait(1.1);
    let state = named(&mut s, "#state");
    assert!(state.ends_with("2 files spoken"), "{state}");
    s.step("window main").unwrap();
    assert_eq!(named(&mut s, "#state"), "saved 0, told ");
}

#[test]
fn parts_of_the_same_kind_have_their_own_timers() {
    let mut s = two();
    s.fill("#words", "second").unwrap();
    s.step("window main").unwrap();
    s.fill("#words", "first").unwrap();
    s.wait(1.1);
    assert_eq!(named(&mut s, "#state"), "saved 1, told ");
    s.step("window w1").unwrap();
    assert_eq!(named(&mut s, "#state"), "saved 1, told ");
    // A closed window's part has nothing left that goes on.
    s.click("button \"Speak\"").unwrap();
    s.step("close").unwrap();
    assert!(!s.look().contains("plays a sound"), "{}", s.look());
}

#[test]
fn the_app_knows_which_window_a_key_and_a_menu_are_for() {
    let mut s = two();
    s.key("primary+j").unwrap();
    s.step("window main").unwrap();
    s.key("primary+j").unwrap();
    assert_eq!(named(&mut s, "#log"), "j in \"w1\", j in \"\"");
    s.fill("#words", "something").unwrap();
    s.step("choose Note > Clear").unwrap();
    assert_eq!(s.find("#words").unwrap().value.as_deref(), Some(""));
    s.fill("#words", "something").unwrap();
    s.step("window w1").unwrap();
    assert!(s.step("choose Note > Clear").is_err(), "this one is empty");
    // A menu's keys too.
    let far = |s: &mut Session| s.nodes().into_iter().any(|n| n.key.as_deref() == Some("end") && n.visible.height() > 1.0);
    assert!(!far(&mut s));
    s.key("primary+e").unwrap();
    assert!(far(&mut s));
    s.step("window main").unwrap();
    assert!(!far(&mut s), "only where it was pressed");
}

#[test]
fn a_window_is_steered_from_elsewhere() {
    let mut s = two();
    assert!(s.find("#words").unwrap().focused, "asked for before it was open");
    s.step("window main").unwrap();
    s.click("button \"Search w1 soon\"").unwrap();
    s.wait(1.1);
    assert_eq!(s.find("#words").unwrap().value.as_deref(), Some(""));
    assert!(!s.find("#words").unwrap().focused);
    s.step("window w1").unwrap();
    let field = s.find("#words").unwrap();
    assert_eq!((field.value.as_deref(), field.focused), (Some("found"), true));
    // A timer belongs to no window, whichever is in front.
    s.click("button \"Tick soon\"").unwrap();
    s.wait(1.1);
    assert_eq!(named(&mut s, "#log"), "tick None");
}

#[test]
fn one_window_is_hidden_and_shown_by_itself() {
    let mut s = two();
    s.step("window main").unwrap();
    s.click("button \"Hide w1\"").unwrap();
    assert!(!s.hidden(), "the first is still there");
    assert!(s.look().contains("the window w1 is hidden"), "{}", s.look());
    s.click("button \"Show w9\"").unwrap();
    s.click("button \"Show w1\"").unwrap();
    assert_eq!(named(&mut s, "#log"), "back w1");
    assert!(s.look().contains("[w1]"), "it is in front: {}", s.look());
}

#[test]
fn the_app_learns_where_its_windows_are() {
    let mut s = two();
    let there = Place { at: Some(Point::new(-300.0, 40.0)), size: Size::new(500.0, 420.0), maximized: false };
    s.place(there);
    s.step("window main").unwrap();
    s.step("set size 900x700").unwrap();
    let runtime = |s: &mut Session| s.nodes()[0].rect.width();
    assert_eq!(runtime(&mut s), 900.0);
    s.step("window w1").unwrap();
    assert_eq!(runtime(&mut s), 500.0);
    let again = Window::new("w1", "w1", 1.0, 1.0).placed(there);
    assert_eq!((again.at, again.size, again.maximized), (there.at, there.size, false));
}
