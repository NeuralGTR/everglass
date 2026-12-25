//! The editor for code, used the way a person uses it.

use std::ops::Range;

use everglass::agent::Session;
use everglass::prelude::*;
use everglass::{Input, Mods, PaintMode, Point, Vec2, WheelUnit};

struct Page {
    text: String,
    /// The app takes what is written.
    takes: bool,
    selected: Range<usize>,
}

#[derive(Clone)]
enum Msg {
    Text(String),
    Selected(Range<usize>),
    Send,
    Find(&'static str),
    Reset,
}

impl App for Page {
    type Msg = Msg;
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Text(t) => self.text = t,
            Msg::Selected(r) => self.selected = r,
            Msg::Send => self.text = format!("sent {}", self.text),
            Msg::Find(words) => {
                let at = self.text.find(words).unwrap();
                cx.select("code", at..at + words.len());
            }
            Msg::Reset => self.text = "new".into(),
        }
    }
    fn key(&self, key: &Key, _: Mods) -> Option<Msg> {
        match key {
            Key::F(1) => Some(Msg::Find("line 900")),
            Key::F(2) => Some(Msg::Reset),
            _ => None,
        }
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let mut page = code(self.text.as_str()).key("code").label("Code").numbers().on_select(Msg::Selected).on_submit(Msg::Send);
        if self.takes {
            page = page.on_input(Msg::Text);
        }
        col()
            .w_full()
            .h_full()
            .align(Align::Stretch)
            .child(page.grow().p(10.0))
            .child(text(format!("{:?}", self.selected)).key("selected").fixed())
            .child(ui::button(&env.theme, "After", Msg::Send))
    }
}

fn page(text: &str) -> Session {
    let mut s = everglass::test(Page { text: text.into(), takes: true, selected: 0..0 });
    s.click("#code").unwrap();
    s.key("primary+home").unwrap();
    s
}

fn value(s: &mut Session) -> String {
    s.find("#code").unwrap().value.unwrap()
}

fn keys(s: &mut Session, keys: &str) {
    keys.split(' ').for_each(|k| s.key(k).unwrap());
}

#[test]
fn enter_goes_under_the_line_before_it() {
    let mut s = page("");
    s.type_text("fn a() {").unwrap();
    keys(&mut s, "enter");
    s.type_text("b();").unwrap();
    keys(&mut s, "enter");
    s.type_text("}").unwrap();
    assert_eq!(value(&mut s), "fn a() {\n    b();\n    }");
    // Between two brackets the second goes on a line of its own.
    let mut s = page("  x = []");
    keys(&mut s, "end left enter");
    assert_eq!(value(&mut s), "  x = [\n      \n  ]");
    s.type_text("1").unwrap();
    assert_eq!(value(&mut s), "  x = [\n      1\n  ]");
}

#[test]
fn tab_indents_and_escape_lets_it_go_on() {
    let mut s = page("one\ntwo\n\nthree");
    keys(&mut s, "right tab");
    assert_eq!(value(&mut s), "o   ne\ntwo\n\nthree", "to the next stop");
    keys(&mut s, "primary+z primary+a tab");
    assert_eq!(value(&mut s), "    one\n    two\n\n    three");
    keys(&mut s, "shift+tab");
    assert_eq!(value(&mut s), "one\ntwo\n\nthree");
    keys(&mut s, "primary+z");
    assert_eq!(value(&mut s), "    one\n    two\n\n    three", "one step takes all lines back");
    keys(&mut s, "escape tab");
    assert!(s.find("button \"After\"").unwrap().focused);
}

#[test]
fn spaces_at_the_start_of_a_line_go_as_they_came() {
    let mut s = page("      x");
    keys(&mut s, "home backspace");
    assert_eq!(value(&mut s), "    x");
    keys(&mut s, "backspace");
    assert_eq!(value(&mut s), "x");
}

#[test]
fn lines_are_moved_and_taken_back() {
    let mut s = page("a\nb\nc");
    keys(&mut s, "alt+down");
    assert_eq!(value(&mut s), "b\na\nc");
    keys(&mut s, "alt+down alt+down");
    assert_eq!(value(&mut s), "b\nc\na");
    keys(&mut s, "alt+up");
    s.type_text("!").unwrap();
    assert_eq!(value(&mut s), "b\n!a\nc", "the caret went along");
    keys(&mut s, "primary+z primary+z primary+z primary+z");
    assert_eq!(value(&mut s), "a\nb\nc");
    keys(&mut s, "shift+primary+z");
    assert_eq!(value(&mut s), "b\na\nc");
}

#[test]
fn the_caret_keeps_its_column_past_short_lines() {
    let mut s = page("123456\n12\n123456");
    keys(&mut s, "right right right right right down down");
    s.type_text("|").unwrap();
    assert_eq!(value(&mut s), "123456\n12\n12345|6");
    // Letters of more than one byte, and more than one letter shown as one.
    let mut s = page("e\u{301}🙂日本");
    keys(&mut s, "right right right");
    s.type_text("|").unwrap();
    keys(&mut s, "backspace backspace");
    assert_eq!(value(&mut s), "e\u{301}🙂本");
}

#[test]
fn what_is_selected_is_copied_cut_and_told() {
    let mut s = page("one two\nthree");
    keys(&mut s, "primary+enter");
    assert_eq!(value(&mut s), "sent one two\nthree");
    keys(&mut s, "primary+z");
    let mut s = page("one two\nthree");
    keys(&mut s, "shift+down primary+c");
    assert_eq!(s.copied(), "one two\n");
    assert_eq!(s.find("#selected").unwrap().name, "0..8");
    keys(&mut s, "primary+x end primary+v");
    assert_eq!(value(&mut s), "threeone two\n");
    // Two presses take a word, three a line.
    let r = s.find("#code").unwrap().rect;
    let cell = 13.0 * 0.602;
    let at = Point::new(r.x0 + 10.0 + cell * (4.0 + 9.5), r.y0 + 18.0);
    for (clicks, words) in [(2, "two"), (3, "threeone two\n")] {
        s.app().handle(Input::Down { at, clicks, mods: Mods::default() });
        s.app().handle(Input::Up(at));
        keys(&mut s, "primary+c");
        assert_eq!(s.copied(), words);
    }
}

#[test]
fn a_file_of_many_lines_is_steered_by_keys_mouse_and_app() {
    let text: String = (0..20_000).map(|i| format!("line {i}\n")).collect();
    let mut s = page(&text);
    let sight = |s: &mut Session| s.find("#code").unwrap().lines.unwrap();
    assert_eq!(sight(&mut s).0, 1);
    keys(&mut s, "f1");
    let (first, last, of) = sight(&mut s);
    assert!(first <= 901 && 901 <= last && last - first < 60 && of == 20_001, "{first} {last} {of}");
    keys(&mut s, "primary+c");
    assert_eq!(s.copied(), "line 900");
    s.type_text("here").unwrap();
    assert!(value(&mut s).contains("line 899\nhere\nline 901"));
    keys(&mut s, "primary+end");
    assert_eq!(sight(&mut s).1, 20_001);
    // Looking tells what a person would see, not all of it.
    let look = s.look();
    assert!(look.len() < 6000 && look.contains("line 19999") && !look.contains("line 100\\n"), "{look}");
    keys(&mut s, "pageup pageup");
    assert!(sight(&mut s).1 < 19_990);
    let r = s.find("#code").unwrap().rect;
    s.app().handle(Input::Wheel { at: r.center(), by: Vec2::new(0.0, -1e9), unit: WheelUnit::Pixels });
    assert_eq!(sight(&mut s).0, 1);
}

#[test]
fn selecting_goes_on_past_the_edge() {
    let text: String = (0..500).map(|i| format!("line {i}\n")).collect();
    let mut s = page(&text);
    let r = s.find("#code").unwrap().rect;
    let at = Point::new(r.x0 + 80.0, r.y0 + 40.0);
    s.app().handle(Input::Down { at, clicks: 1, mods: Mods::default() });
    s.app().handle(Input::Move(Point::new(at.x, r.y1 + 40.0)));
    s.wait(1.0);
    s.app().handle(Input::Up(Point::new(at.x, r.y1 + 40.0)));
    keys(&mut s, "primary+c");
    assert!(s.copied().lines().count() > 50, "{}", s.copied().lines().count());
}

#[test]
fn a_long_line_scrolls_sideways_under_the_numbers() {
    let mut s = page(&format!("{}end", "wide ".repeat(100)));
    let picture = s.picture();
    keys(&mut s, "end");
    let moved = s.picture();
    let row = |p: &everglass::agent::Picture, from: usize, to: usize| {
        let wide = usize::from(p.width) * 4;
        (12..28).flat_map(|y| p.rgba[y * wide + from * 4..y * wide + to * 4].to_vec()).collect::<Vec<u8>>()
    };
    assert_ne!(row(&picture, 50, 1000), row(&moved, 50, 1000));
    assert_eq!(row(&picture, 0, 36), row(&moved, 0, 36), "the numbers stay");
}

#[test]
fn text_the_app_puts_in_its_place_has_nothing_to_undo() {
    let mut s = page("old");
    s.type_text("very ").unwrap();
    keys(&mut s, "f2 primary+z");
    assert_eq!(value(&mut s), "new");
}

#[test]
fn text_without_an_ear_is_only_read() {
    let mut s = everglass::test(Page { text: "look at me".into(), takes: false, selected: 0..0 });
    s.click("#code").unwrap();
    s.type_text("no").unwrap();
    keys(&mut s, "backspace enter primary+a primary+x primary+c");
    assert_eq!(value(&mut s), "look at me");
    assert_eq!(s.copied(), "look at me");
}

#[test]
fn an_input_method_writes_at_the_caret() {
    let mut s = page("ab");
    keys(&mut s, "right");
    let before = s.app().caret().unwrap();
    s.app().handle(Input::Preedit { text: "日本".into(), selected: None });
    assert!(s.app().caret().unwrap().x0 > before.x0 + 20.0);
    assert_eq!(value(&mut s), "ab", "nothing is written yet");
    s.app().handle(Input::Preedit { text: String::new(), selected: None });
    s.app().handle(Input::Text("日本".into()));
    assert_eq!(value(&mut s), "a日本b");
}

struct Keys;

impl App for Keys {
    type Msg = String;
    fn update(&mut self, _: String, _: &mut Cx<String>) {}
    fn view(&self, _: &Env) -> El<String> {
        code("KEY=hunter2").key("code").label("Keys").secret().on_input(|s| s).p(10.0)
    }
}

#[test]
fn a_secret_file_is_told_to_nobody() {
    let mut s = everglass::test(Keys);
    s.click("#code").unwrap();
    assert!(!s.look().contains("hunter2"), "{}", s.look());
    keys(&mut s, "primary+a primary+c");
    assert!(!s.copied().contains("hunter2"));
    let shown = s.app().paint(PaintMode::Screen);
    assert!(shown != s.app().paint(PaintMode::Shared), "it is covered in a shared picture");
}
