//! An app that draws in the place of its title bar, as on Windows and Linux, where Everglass draws the window's buttons.

use everglass::prelude::*;
use everglass::{Does, Size, WindowButtons};

#[derive(Default)]
struct Mail {
    asks: bool,
    menus: bool,
    fixed: bool,
    typed: String,
}

#[derive(Clone)]
enum Msg {
    Ask(bool),
    Type(String),
}

impl App for Mail {
    type Msg = Msg;
    fn update(&mut self, m: Msg, _: &mut Cx<Msg>) {
        match m {
            Msg::Ask(yes) => self.asks = yes,
            Msg::Type(t) => self.typed = t,
        }
    }
    fn merged_title_bar(&self) -> bool {
        true
    }
    fn first_window(&self) -> Window {
        Window::new("", "Mail", 800.0, 600.0).resizable(!self.fixed)
    }
    fn languages(&self) -> Vec<String> {
        vec!["en".into(), "de".into(), "ar".into()]
    }
    fn window_buttons(&self, env: &Env) -> WindowButtons {
        match env.language.as_str() {
            "de" => WindowButtons { close: "Fenster schließen".into(), ..WindowButtons::default() },
            _ => WindowButtons::default(),
        }
    }
    fn menus(&self) -> Vec<Menu<Msg>> {
        if self.menus { vec![Menu::new("Mail").item(Item::new("Ask", Msg::Ask(true)))] } else { Vec::new() }
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let t = &env.theme;
        let end = env.title_end;
        let bar = row().key("bar").h(48.0).fixed().px(12.0).gap(8.0).moves_window().child(ui::button(t, "Ask", Msg::Ask(true)));
        let bar = bar.child(spacer()).child(row().key("free").w(end.width as f32).h(end.height as f32).fixed());
        let field = input(&self.typed).key("field").label("Words").on_input(Msg::Type).p(8.0).min_h(44.0).border(1.0, t.border);
        let dialog = self.asks.then(|| ui::dialog(t, "Sure?", Msg::Ask(false), text("Yes?")));
        stack().w_full().h_full().fill(t.background).child(col().w_full().child(bar).child(field)).maybe(dialog)
    }
}

const ALL: [&str; 3] = ["Minimize", "Maximize", "Close window"];

fn button(name: &str) -> String {
    format!("\"{name}\"")
}

#[test]
fn the_buttons_are_drawn_and_do_what_they_say() {
    let mut s = everglass::test(Mail::default());
    assert!(s.find("\"Minimize\"").is_err(), "macOS has its own");
    s.set("buttons").unwrap();
    let rects = ALL.map(|n| s.find(&button(n)).unwrap().rect);
    let right = s.app().env().size.width;
    assert_eq!((rects[2].x1, rects[2].y0, rects[0].x0), (right, 0.0, right - 138.0), "at the end of the top edge");
    // Windows is told that it is the middle one, to show its layouts there.
    assert_eq!((rects[1].x0, rects[1].x1), (right - 92.0, right - 46.0));
    s.set("rtl").unwrap();
    let mirrored = s.find("\"Maximize\"").unwrap().rect;
    assert_eq!((mirrored.x0, mirrored.x1), (46.0, 92.0));
    s.set("no rtl").unwrap();
    assert_eq!(s.find("#free").unwrap().rect.height(), 48.0);
    assert!(rects[0].x0 >= s.find("#bar").unwrap().rect.x1 - 138.0 - 12.0);
    for (name, what) in ALL.into_iter().zip([Does::Minimize, Does::Zoom]) {
        s.click(&button(name)).unwrap();
        assert_eq!(s.asked().last().copied(), Some(what));
    }
    s.set("maximized").unwrap();
    assert!(s.find("\"Maximize\"").is_err());
    s.click("\"Restore\"").unwrap();
    assert_eq!(s.asked().last().copied(), Some(Does::Zoom));
    s.click("\"Close window\"").unwrap();
    assert!(s.ended());
}

#[test]
fn the_bar_moves_the_window_and_the_buttons_do_not() {
    let mut s = everglass::test(Mail::default());
    s.set("buttons").unwrap();
    let bar = s.find("#bar").unwrap().rect;
    let close = s.find("\"Close window\"").unwrap().rect.center();
    let ask = s.find("\"Ask\"").unwrap().rect.center();
    let app = s.app();
    assert!(app.moves_window(bar.center()));
    assert!(!app.moves_window(close) && !app.moves_window(ask));
}

#[test]
fn what_was_typed_stays_and_so_does_the_keyboard() {
    let mut s = everglass::test(Mail::default());
    s.click("#field").unwrap();
    s.type_text("Hel").unwrap();
    // It leaves full screen, and gets its buttons back.
    s.set("buttons").unwrap();
    s.click("\"Minimize\"").unwrap();
    s.type_text("lo").unwrap();
    assert_eq!(s.find("#field").unwrap().value.as_deref(), Some("Hello"));
}

#[test]
fn a_dialog_leaves_the_buttons_alone() {
    let mut s = everglass::test(Mail { asks: true, ..Mail::default() });
    s.set("buttons").unwrap();
    s.click("\"Minimize\"").unwrap();
    assert_eq!(s.asked().last().copied(), Some(Does::Minimize));
    assert!(s.find("#dialog").is_ok(), "it is still open");
}

#[test]
fn the_menu_bar_becomes_the_title_bar() {
    let env = Env { menu_bar: true, size: everglass::Size::new(640.0, 480.0), ..Env::default() };
    let app = Mail { menus: true, ..Mail::default() };
    let mut s = everglass::agent::Session::new(everglass::Runtime::new(app, env, everglass::Fonts::Bundled));
    s.set("buttons").unwrap();
    let (menus, close) = (s.find("#menu-bar").unwrap().rect, s.find("\"Close window\"").unwrap().rect);
    assert_eq!((close.y0, close.y1, close.x1), (menus.y0, menus.y1, menus.x1));
    assert_eq!(s.find("#free").unwrap().rect.width(), 0.0, "the view below it needs no room for them");
    assert!(s.app().moves_window(menus.center()));
    s.step("choose Mail > Ask").unwrap();
    assert!(s.find("#dialog").is_ok());
}

#[test]
fn they_fit_every_window_and_language() {
    let mut s = everglass::test(Mail { fixed: true, ..Mail::default() });
    s.set("buttons").unwrap();
    assert!(s.find("\"Maximize\"").is_err(), "a window that keeps its size has none for it");
    s.set("language de").unwrap();
    assert!(s.find("\"Fenster schließen\"").is_ok());
    s.set("language ar").unwrap();
    assert_eq!(s.find("\"Close window\"").unwrap().rect.x0, 0.0, "they end where reading does");
    let found = everglass::test(Mail::default()).audit_everywhere();
    assert!(found.is_empty(), "{found:?}");
    let mut s = everglass::test(Mail::default());
    for how in ["buttons", "dark", "maximized", "touch", "size 375x812"] {
        s.set(how).unwrap();
        assert!(s.audit().is_empty(), "{how}: {:?}", s.audit());
    }
}

#[test]
fn the_lines_of_the_signs_fill_whole_pixels() {
    let mut s = everglass::test(Mail::default());
    s.set("buttons").unwrap();
    for scale in [1, 2] {
        s.set(&format!("scale {scale}")).unwrap();
        // How many lines a cut through the middle meets, from top to bottom.
        for (name, lines) in [("Minimize", 1), ("Maximize", 2), ("Restore", 3)] {
            s.set(if name == "Restore" { "maximized" } else { "no maximized" }).unwrap();
            let r = s.find(&button(name)).unwrap().rect;
            let ink = s.app().env().theme.text.to_rgba8().to_u8_array();
            let p = s.picture();
            let at = |x: f64, y: usize| {
                let k = 4 * (y * usize::from(p.width) + (x * f64::from(scale)) as usize);
                [p.rgba[k], p.rgba[k + 1], p.rgba[k + 2], p.rgba[k + 3]]
            };
            let (top, end) = ((r.y0 * f64::from(scale)) as usize, (r.y1 * f64::from(scale)) as usize);
            let empty = at(r.x0 + 3.0, top + 3);
            let cut: Vec<_> = (top..end).map(|y| at(r.center().x, y)).filter(|c| *c != empty).collect();
            assert_eq!(cut, vec![ink; lines * scale as usize], "{name} at {scale}");
        }
    }
}

/// An app on macOS, where the system has its buttons, that says how tall its top row is.
struct Tall {
    height: Option<f64>,
    zoom: f64,
    merged: bool,
}

impl App for Tall {
    type Msg = (Option<f64>, f64);
    fn update(&mut self, (height, zoom): Self::Msg, _: &mut Cx<Self::Msg>) {
        (self.height, self.zoom) = (height, zoom);
    }
    fn merged_title_bar(&self) -> bool {
        self.merged
    }
    fn title_bar_height(&self) -> Option<f64> {
        self.height
    }
    fn zoom(&self) -> f64 {
        self.zoom
    }
    fn view(&self, env: &Env) -> El<Self::Msg> {
        let t = &env.theme;
        let bar = row().key("bar").w_full().h(env.title_room.height as f32).fixed().moves_window();
        let bar = bar.child(row().w(env.title_room.width as f32).fixed()).child(text(format!("{:?}", env.window)));
        let lower = ui::button(t, "Lower", (Some(40.0), self.zoom));
        let larger = ui::button(t, "Larger", (self.height, 1.25));
        let usual = ui::button(t, "Usual", (None, self.zoom));
        col().w_full().child(bar).child(lower).child(larger).child(usual)
    }
}

fn on_a_mac(app: Tall) -> everglass::agent::Session {
    // What a window tells: the system's own size, whatever the app wants.
    let env = Env { size: Size::new(800.0, 600.0), title_room: Size::new(92.0, 52.0), ..Env::default() };
    everglass::agent::Session::new(everglass::Runtime::new(app, env, everglass::Fonts::Bundled))
}

#[test]
fn an_app_says_how_tall_its_title_bar_is() {
    let mut s = on_a_mac(Tall { height: Some(64.0), zoom: 1.0, merged: true });
    assert_eq!((s.app().env().title_room, s.app().title_bar_height()), (Size::new(98.0, 64.0), Some(64.0)));
    assert_eq!(s.find("#bar").unwrap().rect.height(), 64.0);
    // It is asked again after everything that happened.
    s.click("\"Lower\"").unwrap();
    assert_eq!((s.find("#bar").unwrap().rect.height(), s.app().title_bar_height()), (40.0, Some(40.0)));
    // The row grows with the zoom, and the buttons are in the middle of it: 91 wide on the screen.
    s.click("\"Larger\"").unwrap();
    assert_eq!((s.app().env().title_room, s.app().title_bar_height()), (Size::new(72.8, 40.0), Some(50.0)));
    s.click("\"Usual\"").unwrap();
    assert_eq!((s.app().env().title_room, s.app().title_bar_height()), (Size::new(73.6, 41.6), None), "52 on the screen");
}

#[test]
fn a_height_that_makes_no_sense_does_no_harm() {
    let of = |height: f64, zoom: f64, merged: bool| {
        let mut s = on_a_mac(Tall { height: Some(height), zoom, merged });
        (s.app().env().title_room.height, s.app().title_bar_height())
    };
    assert_eq!(of(f64::NAN, 1.0, true), (52.0, None));
    assert_eq!(of(3.0, 1.0, true), (28.0, Some(28.0)), "the buttons need room");
    assert_eq!(of(64.0, 2.0, true), (50.0, Some(100.0)), "it says what it really is");
    assert_eq!(of(64.0, 1.0, false).1, None, "with a title bar of its own there is nothing to say");
}

#[test]
fn where_the_system_has_no_buttons_the_height_changes_nothing() {
    let mut s = everglass::test(Tall { height: Some(64.0), zoom: 1.0, merged: true });
    assert_eq!(s.app().env().title_room, Size::ZERO, "as in full screen, and on Windows and Linux");
}
