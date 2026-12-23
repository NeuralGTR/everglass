//! Where the pointer is, and presses beside something.

use everglass::prelude::*;
use everglass::{Input, Pen, Point};

#[derive(Default)]
struct Page {
    at: Option<Point>,
    open: bool,
    words: String,
    pressed: usize,
}

#[derive(Clone)]
enum Msg {
    At(Option<Point>),
    Words(String),
    Close,
    Press,
}

impl App for Page {
    type Msg = Msg;
    fn update(&mut self, m: Msg, _: &mut Cx<Msg>) {
        match m {
            Msg::At(at) => self.at = at,
            Msg::Words(w) => (self.words, self.open) = (w, true),
            Msg::Close => self.open = false,
            Msg::Press => self.pressed += 1,
        }
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let list = || {
            col()
                .key("list")
                .on_press_outside(Msg::Close)
                .child(text("Ada").key("inside"))
                .child(ui::button(&env.theme, "More", Msg::Press).popup(Side::Below, || col().p(20.0).child(text("Deeper"))))
        };
        col()
            .gap(10.0)
            .child(canvas(|_| ()).key("chart").label("Chart").w(200.0).h(100.0).p(10.0).on_point(Msg::At))
            .child(input(self.words.as_str()).key("field").label("Name").w(200.0).on_input(Msg::Words))
            .maybe(self.open.then(list))
            .child(ui::button(&env.theme, "Other", Msg::Press).focusable(false))
            .child(text(format!("{:?} {}", self.at.map(|p| (p.x, p.y)), self.pressed)).key("told"))
    }
}

#[test]
fn a_drawing_hears_where_the_pointer_is() {
    let mut s = everglass::test(Page::default());
    let told = |s: &mut everglass::agent::Session| s.find("#told").unwrap().name;
    s.step("point #chart 30 25").unwrap();
    assert_eq!(told(&mut s), "Some((20.0, 15.0)) 0", "without the padding");
    s.step("point #chart 31 25").unwrap();
    assert_eq!(told(&mut s), "Some((21.0, 15.0)) 0");
    s.step("hover #field").unwrap();
    assert_eq!(told(&mut s), "None 0");
    s.step("point #chart 30 25").unwrap();
    s.app().handle(Input::Leave);
    assert_eq!(told(&mut s), "None 0");
    assert!(s.step("point #chart 300 25").is_err(), "beside it");
}

#[test]
fn a_press_outside_is_heard_and_still_does_its_own() {
    let mut s = everglass::test(Page::default());
    s.click("#field").unwrap();
    s.type_text("A").unwrap();
    assert!(s.find("#field").unwrap().focused, "what opened did not take the keyboard");
    s.click("#inside").unwrap();
    s.click("button \"More\"").unwrap();
    let before = s.find("#told").unwrap().name;
    s.click("\"Deeper\"").unwrap();
    assert_eq!(s.find("#told").unwrap().name, before, "words in a card are not the button that opened it");
    assert!(s.find("\"Deeper\"").is_ok());
    assert!(s.find("#list").is_ok(), "in it, and in what it opened");
    s.key("escape").unwrap();
    s.click("#field").unwrap();
    assert!(s.find("#list").is_err());
    s.type_text("d").unwrap();
    assert_eq!(s.find("#field").unwrap().value.as_deref(), Some("Ad"));
    let before = s.find("#told").unwrap().name;
    s.click("button \"Other\"").unwrap();
    assert!(s.find("#list").is_err());
    assert_ne!(s.find("#told").unwrap().name, before, "the button was pressed too");
}

struct Shows(fn() -> El<()>);

impl App for Shows {
    type Msg = ();
    fn update(&mut self, (): (), _: &mut Cx<()>) {}
    fn view(&self, _: &Env) -> El<()> {
        (self.0)()
    }
}

#[test]
fn code_that_is_only_read_shows_no_caret_after_a_press() {
    let mut s = everglass::test(Shows(|| code("one\ntwo").key("code").label("Code").w(200.0).h(100.0)));
    let before = s.picture().rgba;
    s.click("#code").unwrap();
    assert!(s.find("#code").unwrap().focused);
    assert!(before == s.picture().rgba);
    s.key("shift+left").unwrap();
    assert!(before != s.picture().rgba, "it can still be selected");
    // Who came by keyboard sees where they are.
    let mut s = everglass::test(Shows(|| code("one\ntwo").key("code").label("Code").w(200.0).h(100.0)));
    s.key("tab").unwrap();
    assert!(before != s.picture().rgba);
}

#[test]
fn words_in_a_drawing_have_a_weight() {
    let drawn = |app: fn() -> El<()>| everglass::test(Shows(app)).picture().rgba;
    let usual = drawn(|| canvas(write).label("Total").w(100.0).h(40.0));
    let bold = drawn(|| canvas(|pen| pen.weight(700.0, write)).label("Total").w(100.0).h(40.0));
    let after = drawn(|| {
        canvas(|pen| {
            pen.weight(700.0, |_| ());
            write(pen);
        })
        .label("Total")
        .w(100.0)
        .h(40.0)
    });
    assert!(usual != bold);
    assert!(usual == after, "only what is in it");
}

fn write(pen: &mut Pen<'_>) {
    pen.words(Point::new(5.0, 20.0), Align::Start, 20.0, pen.theme.text, "128");
}
