//! What people know from other programs on a computer: everything larger, a menu on a link, the rest of the Edit menu, a press
//! that comes twice, and a notification that makes no sound.

use everglass::agent::{Recorder, Session};
use everglass::prelude::*;
use everglass::{Does, Fonts, Input, Menu, Mods, Notice, Point, Runtime, Size, Vec2};

struct Post {
    zoom: f64,
    words: String,
    opened: usize,
    renamed: usize,
    starred: usize,
    settings: bool,
    pasted: usize,
}

#[derive(Clone)]
enum Msg {
    Words(String),
    Open,
    Rename,
    Star,
    Settings,
    Pasted,
    Tell(bool),
    Told,
}

impl App for Post {
    type Msg = Msg;
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Words(w) => self.words = w,
            Msg::Open => self.opened += 1,
            Msg::Rename => self.renamed += 1,
            Msg::Star => self.starred += 1,
            Msg::Settings => self.settings = true,
            Msg::Pasted => self.pasted += 1,
            Msg::Tell(false) => cx.notify("Loud", "It rings."),
            Msg::Tell(true) => cx.notify_as(Notice::new("Quiet", "It only shows.").quiet(), Some(Msg::Told)),
            Msg::Told => cx.copy("told"),
        }
    }
    fn zoom(&self) -> f64 {
        self.zoom
    }
    fn menus(&self) -> Vec<Menu<Msg>> {
        let edit = [
            (Does::PastePlain, "Paste plain"),
            (Does::Delete, "Delete"),
            (Does::Speak, "Speak"),
            (Does::StopSpeaking, "Stop"),
            (Does::SelectAll, "All"),
        ];
        vec![edit.into_iter().fold(Menu::new("Edit"), |m, (d, w)| m.item(Item::does(d, w)))]
    }
    fn windows(&self) -> Vec<Window> {
        self.settings.then(|| Window::new("settings", "Settings", 300.0, 200.0)).into_iter().collect()
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let size = format!("{:.0} by {:.0}", env.size.width, env.size.height);
        if !env.window.is_empty() {
            return text(size);
        }
        let t = &env.theme;
        let links = [
            Span::new("See "),
            Span::new("the page").link("https://example.com/a?b=c"),
            Span::new(" or "),
            Span::new("the file").link("file:notes.txt"),
            Span::new(" or "),
            Span::new("the mail").link("mailto:someone@example.com"),
        ];
        let field = input(self.words.clone()).key("field").label("Field").size(300.0, 30.0).on_input(Msg::Words).spelled();
        let secret = input("hunter two").key("secret").label("Secret").size(300.0, 30.0).secret().on_input(Msg::Words);
        let star = ui::button(t, "Star", Msg::Star).key("star");
        let chat = row().key("chat").w(300.0).p(8.0).child(text("A chat")).child(star).on_press(Msg::Open).on_double_press(Msg::Rename);
        col()
            .align(Align::Start)
            .p(20.0)
            .gap(12.0)
            .child(text(size).key("size"))
            .child(rich(links.to_vec()).key("links"))
            .child(row().child(field).on_paste(|_| Msg::Pasted))
            .child(secret)
            .child(chat)
            .child(ui::button(t, "Settings", Msg::Settings).key("settings"))
            .child(ui::button(t, "Loud", Msg::Tell(false)))
            .child(ui::button(t, "Quiet", Msg::Tell(true)))
    }
}

fn post() -> Post {
    Post { zoom: 1.0, words: "one two".into(), opened: 0, renamed: 0, starred: 0, settings: false, pasted: 0 }
}

fn session() -> Session {
    everglass::test(post())
}

fn zoomed(zoom: f64) -> Session {
    let env = Env { size: Size::new(800.0, 600.0), scale: 2.0, title_room: Size::new(80.0, 30.0), ..Env::default() };
    Session::new(Runtime::new(Post { zoom, ..post() }, env, Fonts::Bundled))
}

#[test]
fn an_app_can_show_everything_larger() {
    let (mut plain, mut large) = (zoomed(1.0), zoomed(1.25));
    let env = large.app().env().clone();
    assert_eq!((env.size, env.scale, env.zoom), (Size::new(640.0, 480.0), 2.5, 1.25), "the window is as large as before");
    assert_eq!(env.title_room, Size::new(64.0, 24.0), "the system's buttons don't grow with it");
    assert_eq!(large.find("#size").unwrap().name, "640 by 480");
    // As large in its own points, so larger on the screen, in a picture of the same size.
    let [a, b] = [&mut plain, &mut large].map(|s| s.find("#field").unwrap().rect.size());
    assert_eq!(a, b);
    let of = |s: &mut Session| Image::decode(&s.png()).unwrap();
    let (a, b) = (of(&mut plain), of(&mut large));
    assert_eq!((a.width(), a.height()), (b.width(), b.height()));
    assert_ne!(a.plain_pixels(), b.plain_pixels());
    large.click("#settings").unwrap();
    assert_eq!(large.windows(), ["", "settings"]);
    assert!(large.find("\"240 by 160\"").is_ok(), "{}", large.look());
}

#[test]
fn a_zoom_changes_while_the_app_runs_and_stays_within_reason() {
    struct Page(f64);
    impl App for Page {
        type Msg = f64;
        fn update(&mut self, z: f64, _: &mut Cx<f64>) {
            self.0 = z;
        }
        fn zoom(&self) -> f64 {
            self.0
        }
        fn view(&self, env: &Env) -> El<f64> {
            let to = [2.0, 100.0, 0.0, f64::NAN];
            let all = to.map(|z| ui::button(&env.theme, z.to_string(), z).key(format!("to{z}")));
            col().align(Align::Start).children(all)
        }
    }
    let mut s = everglass::test(Page(1.0));
    let whole = s.app().env().size;
    for (press, zoom) in [("#to2", 2.0), ("#to100", 3.0), ("#to0", 0.5), ("#toNaN", 1.0), ("#to2", 2.0)] {
        s.click(press).unwrap();
        let env = s.app().env().clone();
        assert_eq!(env.zoom, zoom, "{press}");
        assert!((env.size * zoom - whole).to_vec2().hypot() < 0.001 && (env.scale - zoom).abs() < 0.001, "{press}: {env:?}");
    }
    // The window becomes smaller, as its frame tells it: that isn't zoomed yet.
    let env = Env { size: Size::new(500.0, 400.0), scale: 1.0, zoom: 1.0, ..s.app().env().clone() };
    s.app().set_env(env);
    assert_eq!(s.app().env().size, Size::new(250.0, 200.0));
}

#[test]
fn a_link_has_a_menu_for_its_address() {
    let mut s = session();
    s.step("right-click link \"the page\"").unwrap();
    assert!(s.audit().is_empty(), "{:#?}", s.audit());
    s.click("menu-item \"Copy link\"").unwrap();
    assert_eq!(s.copied(), "https://example.com/a?b=c");
    assert!(s.opened().is_empty());
    s.step("right-click link \"the page\"").unwrap();
    s.click("menu-item \"Open link\"").unwrap();
    assert_eq!(s.opened(), ["https://example.com/a?b=c"]);
    s.step("right-click link \"the mail\"").unwrap();
    s.click("menu-item \"Open link\"").unwrap();
    assert_eq!(s.opened()[1..], ["mailto:someone@example.com"]);
    // What only means something to the app has none, and neither do the words beside a link.
    s.step("right-click link \"the file\"").unwrap();
    assert!(s.find("menu-item \"Copy link\"").is_err() && s.find("menu-item \"Copy\"").is_ok(), "{}", s.look());
    s.key("escape").unwrap();
    let at = s.find("#links").unwrap().rect.origin() + Vec2::new(5.0, 8.0);
    s.app().handle(Input::Context(at));
    assert!(s.find("menu-item \"Copy link\"").is_err() && s.find("menu-item \"Copy\"").is_ok(), "{}", s.look());
}

#[test]
fn only_the_words_are_pasted_when_that_is_asked() {
    let mut s = session();
    let dot = Image::from_rgba(1, 1, vec![0, 0, 0, 255]).unwrap();
    s.click("#field").unwrap();
    s.app().handle(Input::PasteThing(everglass::Pasted::Picture(dot)));
    s.key("primary+a").unwrap();
    s.key("primary+c").unwrap();
    s.key("right").unwrap();
    s.step("choose Edit > Paste plain").unwrap();
    assert_eq!(s.find("#field").unwrap().value.as_deref(), Some("one twoone two"));
    s.key(Does::PastePlain.keys().unwrap()).unwrap();
    assert_eq!(s.find("#field").unwrap().value.as_deref(), Some("one twoone twoone two"));
}

#[test]
fn delete_takes_only_what_is_selected() {
    let mut s = session();
    s.click("#field").unwrap();
    s.key("home").unwrap();
    s.step("choose Edit > Delete").unwrap();
    assert_eq!(s.find("#field").unwrap().value.as_deref(), Some("one two"), "nothing was selected");
    s.step("choose Edit > All").unwrap();
    s.step("choose Edit > Delete").unwrap();
    assert_eq!(s.find("#field").unwrap().value.as_deref(), Some(""));
}

#[test]
fn a_text_is_read_aloud_and_never_a_secret() {
    let mut s = session();
    s.step("choose Edit > Speak").unwrap();
    assert!(s.said().is_empty(), "there is nothing to read");
    s.click("#field").unwrap();
    s.step("choose Edit > Speak").unwrap();
    s.step("choose Edit > Stop").unwrap();
    assert_eq!(s.said(), [Some("one two".to_owned()), None]);
    s.click("#secret").unwrap();
    s.step("choose Edit > All").unwrap();
    s.step("choose Edit > Speak").unwrap();
    assert_eq!(s.said().len(), 2, "{:?}", s.said());
}

#[test]
fn a_word_is_learned_from_the_menu() {
    let mut s = everglass::test(Post { words: "a wrod here wrod".into(), ..post() });
    s.dictionary(|w, _| (w == "wrod").then(|| vec!["word".to_owned()]));
    s.wait(1.0);
    assert_eq!(s.find("#field").unwrap().misspelled, ["wrod", "wrod"]);
    let word = s.find("#field").unwrap().rect.origin() + Vec2::new(22.0, 14.0);
    s.app().handle(Input::Context(word));
    s.wait(0.1);
    assert!(s.find("menu-item \"word\"").is_ok(), "{}", s.look());
    s.click("menu-item \"Learn spelling\"").unwrap();
    s.wait(1.0);
    assert!(s.find("#field").unwrap().misspelled.is_empty(), "both");
    // The dictionary here still says that it is wrong, as one that takes no words would.
    s.fill("#field", "wrod again").unwrap();
    s.wait(1.0);
    assert!(s.find("#field").unwrap().misspelled.is_empty());
    s.app().handle(Input::Context(word));
    assert!(s.find("menu-item \"Learn spelling\"").is_err());
}

#[test]
fn selected_words_are_looked_up_on_a_mac_and_never_a_secret() {
    let mut s = session();
    s.click("#field").unwrap();
    s.key("primary+a").unwrap();
    s.step("right-click #field").unwrap();
    let there = s.find("menu-item \"Look up “one two”\"").is_ok();
    assert_eq!(there, cfg!(target_os = "macos"));
    if there {
        s.click("menu-item \"Look up “one two”\"").unwrap();
        assert_eq!(s.looked_up(), ["one two"]);
    }
    s.key("escape").unwrap();
    s.click("#secret").unwrap();
    s.key("primary+a").unwrap();
    s.step("right-click #secret").unwrap();
    assert!(!s.look().contains("Look up"), "{}", s.look());
}

#[test]
fn the_second_of_two_presses_does_something_of_its_own() {
    let counts = |s: &mut Session| {
        let look = s.look();
        assert!(look.contains("takes a double-click"), "{look}");
        look
    };
    let mut s = everglass::test(Counted(post()));
    counts(&mut s);
    s.step("double-click #chat").unwrap();
    assert_eq!(s.find("#counts").unwrap().name, "1 opened, 1 renamed, 0 starred");
    s.click("#chat").unwrap();
    s.click("#chat").unwrap();
    assert_eq!(s.find("#counts").unwrap().name, "3 opened, 1 renamed, 0 starred", "two that are apart are two");
    // A button in it is pressed for itself.
    s.step("double-click #star").unwrap();
    assert_eq!(s.find("#counts").unwrap().name, "3 opened, 1 renamed, 2 starred");
    // Let go beside it.
    let at = s.find("#chat").unwrap().rect.origin() + Vec2::new(12.0, 12.0);
    s.app().handle(Input::Down { at, clicks: 2, mods: Mods::default() });
    s.app().handle(Input::Up(Point::new(at.x, 900.0)));
    assert_eq!(s.find("#counts").unwrap().name, "3 opened, 1 renamed, 2 starred");
}

#[test]
fn two_presses_are_written_down_as_one_step() {
    let file = std::env::temp_dir().join(format!("everglass-twice-{}", std::process::id()));
    let mut s = everglass::test(Counted(post()));
    let mut r = Recorder::new(std::fs::File::create(&file).unwrap());
    let at = s.find("#chat").unwrap().rect.origin() + Vec2::new(12.0, 12.0);
    for clicks in [1, 2] {
        for input in [Input::Down { at, clicks, mods: Mods::default() }, Input::Up(at)] {
            r.saw(s.app(), &input).unwrap();
            s.app().handle(input);
        }
    }
    drop(r);
    let said = std::fs::read_to_string(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    assert_eq!(said.lines().collect::<Vec<_>>(), ["double-click #chat"]);
    let mut again = everglass::test(Counted(post()));
    again.step(said.trim()).unwrap();
    assert_eq!(again.find("#counts").unwrap().name, s.find("#counts").unwrap().name);
}

#[test]
fn a_notification_can_come_without_a_sound() {
    let mut s = session();
    s.click("\"Loud\"").unwrap();
    s.click("\"Quiet\"").unwrap();
    let said: Vec<_> = s.notices().iter().map(|n| (n.title.as_str(), n.quiet, n.number.is_some())).collect();
    assert_eq!(said, [("Loud", false, false), ("Quiet", true, true)]);
    s.step("notification Quiet").unwrap();
    assert_eq!(s.copied(), "told");
}

/// The same with its numbers in sight.
struct Counted(Post);

impl App for Counted {
    type Msg = Msg;
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        self.0.update(m, cx);
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let p = &self.0;
        let counts = format!("{} opened, {} renamed, {} starred", p.opened, p.renamed, p.starred);
        col().child(text(counts).key("counts")).child(p.view(env))
    }
}
