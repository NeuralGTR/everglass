//! Menus, and an app that goes on without its window.

use everglass::prelude::*;
use everglass::{Fonts, Input, Point, Runtime, Size, agent::Session};

/// Goes on in the tray when its window is closed.
#[derive(Default)]
struct Mail {
    words: String,
    unread: usize,
    asks: bool,
    settings: bool,
    waits: bool,
    back: usize,
}

#[derive(Clone)]
enum Msg {
    Words(String),
    Listen,
    Came,
    Hide,
    Show,
    AskQuit,
    Back,
    Settings(bool),
}

impl App for Mail {
    type Msg = Msg;
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Words(w) => self.words = w,
            Msg::Listen => cx.every("mail", 1.0, Msg::Came),
            Msg::Came => self.unread += 1,
            Msg::Hide => cx.hide(),
            Msg::Show => cx.show(),
            Msg::Back => self.back += 1,
            Msg::AskQuit => self.asks = true,
            Msg::Settings(yes) => self.settings = yes,
        }
    }
    fn closing(&self) -> Option<Msg> {
        Some(Msg::Hide)
    }
    fn leaving(&self) -> Option<Msg> {
        (self.unread > 0).then_some(Msg::AskQuit)
    }
    fn came_back(&self) -> Option<Msg> {
        Some(Msg::Back)
    }
    fn one_copy(&self) -> Option<String> {
        Some("com.example.mail".into())
    }
    fn badge(&self) -> Option<String> {
        (self.unread > 0).then(|| self.unread.to_string())
    }
    fn menu_bar_waits(&self) -> bool {
        self.waits
    }
    fn app_menu(&self) -> AppMenu<Msg> {
        let items = vec![Item::new("Einstellungen…", Msg::Settings(true)).keys("primary+,")];
        AppMenu { title: "Post".into(), items, quit: "{name} beenden".into(), ..AppMenu::default() }
    }
    fn menus(&self) -> Vec<Menu<Msg>> {
        let edit = [
            (Does::Undo, "Undo"),
            (Does::Redo, "Redo"),
            (Does::Cut, "Cut"),
            (Does::Copy, "Copy"),
            (Does::Paste, "Paste"),
            (Does::SelectAll, "All"),
        ];
        let window = Menu::new("Window").item(Item::does(Does::Minimize, "Small")).item(Item::does(Does::CloseWindow, "Close"));
        let quit = Item::does(Does::Quit, "Leave");
        vec![edit.into_iter().fold(Menu::new("Edit"), |m, (d, w)| m.item(Item::does(d, w))), window.item(quit)]
    }
    fn tray(&self) -> Option<Tray<Msg>> {
        let dot = Image::from_rgba(1, 1, vec![0, 0, 0, 255])?;
        Some(Tray::new(dot, "Mail", Menu::new("Mail").item(Item::new("Open", Msg::Show))).shape())
    }
    fn windows(&self) -> Vec<Window> {
        self.settings.then(|| Window::new("settings", "Settings", 300.0, 200.0)).into_iter().collect()
    }
    fn closed(&self, _: &str) -> Option<Msg> {
        Some(Msg::Settings(false))
    }
    fn view(&self, env: &Env) -> El<Msg> {
        if !env.window.is_empty() {
            return text("Nothing to set");
        }
        let t = &env.theme;
        let field = input(self.words.clone()).key("answer").label("Answer").on_input(Msg::Words).p(8.0).border(1.0, t.muted);
        col()
            .p(20.0)
            .gap(8.0)
            .child(field)
            .child(ui::button(t, "Listen", Msg::Listen))
            .child(text(format!("{} new", self.unread)))
            .child(text(format!("back {}", self.back)))
    }
}

/// As on Windows and Linux, where the bar is drawn in the window.
fn drawn(app: Mail) -> Session {
    let env = Env { menu_bar: true, size: Size::new(640.0, 480.0), ..Env::default() };
    Session::new(Runtime::new(app, env, Fonts::Bundled))
}

#[test]
fn closing_hides_and_the_app_goes_on() {
    let mut s = everglass::test(Mail::default());
    s.click("\"Listen\"").unwrap();
    s.step("close").unwrap();
    assert!(s.hidden() && !s.ended() && s.look().contains("the first window is hidden"));
    assert!(s.click("\"Listen\"").unwrap_err().contains("hidden"), "no one can press what isn't there");
    s.wait(3.0);
    assert_eq!(s.app().badge().as_deref(), Some("3"), "timers go on");
    s.step("tray Open").unwrap();
    assert!(!s.hidden() && s.find("\"3 new\"").is_ok());
    s.step("close").unwrap();
    s.step("show").unwrap();
    assert!(!s.hidden() && s.step("show").is_err());
}

#[test]
fn the_app_is_told_when_its_window_is_back() {
    let mut s = everglass::test(Mail::default());
    s.step("tray Open").unwrap();
    assert!(s.find("\"back 0\"").is_ok(), "it wasn't away");
    for (n, way) in ["show", "tray Open", "open mail://1"].into_iter().enumerate() {
        s.step("close").unwrap();
        s.step(way).unwrap();
        assert!(!s.hidden() && s.find(&format!("\"back {}\"", n + 1)).is_ok(), "{way}");
    }
}

#[test]
fn closing_ends_the_app_where_a_window_can_t_be_hidden() {
    struct Beside;
    impl App for Beside {
        type Msg = ();
        fn update(&mut self, (): (), cx: &mut Cx<()>) {
            cx.hide_or_quit();
        }
        fn view(&self, _: &Env) -> El<()> {
            text("Here")
        }
        fn closing(&self) -> Option<()> {
            Some(())
        }
    }
    for (set, ends) in [("hides", false), ("no hides", true)] {
        let mut s = everglass::test(Beside);
        s.set(set).unwrap();
        s.step("close").unwrap();
        assert_eq!((s.ended(), s.hidden()), (ends, !ends), "{set}");
    }
}

#[test]
fn quitting_is_not_closing() {
    let mut s = everglass::test(Mail::default());
    assert!(s.step("quit").unwrap_err().contains("end here"), "nothing to ask");
    s.click("\"Listen\"").unwrap();
    s.wait(1.1);
    s.step("quit").unwrap();
    assert!(!s.hidden() && !s.ended());
    let mut s = everglass::test(Mail::default());
    s.step("choose Window > Leave").unwrap();
    assert!(s.ended() && !s.hidden());
}

#[test]
fn without_a_word_on_quitting_it_is_closing() {
    struct Plain;
    impl App for Plain {
        type Msg = ();
        fn update(&mut self, (): (), cx: &mut Cx<()>) {
            cx.hide();
        }
        fn closing(&self) -> Option<()> {
            Some(())
        }
        fn view(&self, _: &Env) -> El<()> {
            text("Plain")
        }
    }
    let mut s = everglass::test(Plain);
    s.step("quit").unwrap();
    assert!(s.hidden(), "it was asked");
}

#[test]
fn the_app_menu_comes_first_where_the_system_has_none() {
    let mut s = everglass::test(Mail::default());
    assert!(s.look().contains("Post > Einstellungen…"), "{}", s.look());
    s.key("primary+,").unwrap();
    assert_eq!(s.windows(), ["", "settings"]);
    s.step("choose Window > Close").unwrap();
    assert_eq!(s.windows(), [""], "the window in front, not the first one");
    assert!(!s.hidden());
}

fn edits(s: &mut Session, choose: impl Fn(&mut Session, &str)) {
    s.click("#answer").unwrap();
    s.type_text("hello").unwrap();
    choose(s, "All");
    choose(s, "Cut");
    assert_eq!((s.find("#answer").unwrap().value.as_deref(), s.copied()), (Some(""), "hello"));
    choose(s, "Paste");
    choose(s, "Paste");
    assert_eq!(s.find("#answer").unwrap().value.as_deref(), Some("hellohello"));
    choose(s, "Undo");
    assert_eq!(s.find("#answer").unwrap().value.as_deref(), Some("hello"));
    choose(s, "Redo");
    assert_eq!(s.find("#answer").unwrap().value.as_deref(), Some("hellohello"));
}

#[test]
fn a_menu_edits_the_field_that_has_the_keyboard() {
    edits(&mut everglass::test(Mail::default()), |s, what| s.step(&format!("choose Edit > {what}")).unwrap());
}

#[test]
fn so_does_the_drawn_bar() {
    let mut s = drawn(Mail::default());
    edits(&mut s, |s, what| {
        s.click("menu-item \"Edit\"").unwrap();
        s.click(&format!("menu-item \"{what}\"")).unwrap();
    });
    s.click("menu-item \"Window\"").unwrap();
    s.click("menu-item \"Small\"").unwrap();
    assert_eq!(s.asked(), [Does::Minimize]);
    s.key("primary+w").unwrap();
    assert!(s.hidden(), "its keys work too");
}

#[test]
fn a_bar_that_waits_comes_with_alt() {
    let mut s = drawn(Mail { waits: true, ..Mail::default() });
    let bar = "menu-item \"Edit\"";
    assert!(s.find(bar).is_err());
    s.key("primary+,").unwrap();
    assert_eq!(s.windows().len(), 2, "keys work without the bar");
    s.step("close").unwrap();

    s.click("#answer").unwrap();
    s.type_text("hello").unwrap();
    s.step("alt").unwrap();
    assert!(s.audit().is_empty(), "{:#?}", s.audit());
    s.key("right").unwrap();
    s.key("enter").unwrap();
    s.click("menu-item \"All\"").unwrap();
    assert!(s.find(bar).is_err(), "it goes once something was chosen");
    s.type_text("bye").unwrap();
    assert_eq!(s.find("#answer").unwrap().value.as_deref(), Some("bye"), "and the keyboard is back in the field");

    for away in ["alt", "key escape"] {
        s.step("alt").unwrap();
        s.step(away).unwrap();
        assert!(s.find(bar).is_err(), "{away}");
    }
    s.step("alt").unwrap();
    s.app().handle(Input::Down { at: Point::new(600.0, 400.0), clicks: 1, mods: Mods::default() });
    assert!(s.find(bar).is_err(), "a press elsewhere");

    let mut s = drawn(Mail::default());
    s.step("alt").unwrap();
    assert!(s.find(bar).is_ok(), "one that doesn't wait stays");
}

/// A long list, with a menu in each row that waits for the pointer.
struct Long(usize);

impl App for Long {
    type Msg = ();

    fn update(&mut self, _: (), _: &mut Cx<()>) {}

    fn view(&self, _: &Env) -> El<()> {
        let row = |n: usize| {
            let menu = text("More")
                .on_press(())
                .key(format!("more-{n}"))
                .on_approach()
                .popup(Side::Below, || col().child(text("Rename").on_press(())));
            row().key(format!("row-{n}")).group().on_press(()).child(text(format!("Chat {n}"))).child(menu)
        };
        col().w_full().h_full().scroll().children((0..self.0).map(row))
    }
}

#[test]
fn a_long_list_is_read_in_a_time_that_grows_with_its_length() {
    let time = |many: usize| {
        let mut s = everglass::test(Long(many));
        s.look();
        // The fastest of a few, as other tests run at the same time.
        (0..3)
            .map(|_| {
                let since = std::time::Instant::now();
                s.click("#more-1").unwrap();
                assert!(s.look().contains("Rename"));
                s.key("Escape").unwrap();
                since.elapsed()
            })
            .min()
            .unwrap()
    };
    let (short, long) = (time(200), time(2000));
    println!("{short:?}, {long:?}");
    assert!(long < short * 40, "Ten times as much took {short:?} and then {long:?}");
}
