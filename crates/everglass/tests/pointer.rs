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

#[test]
fn the_middle_button_closes_a_tab_and_nothing_behind_a_menu() {
    struct Tabs(Vec<usize>);
    impl App for Tabs {
        type Msg = Option<usize>;
        fn update(&mut self, m: Option<usize>, _: &mut Cx<Option<usize>>) {
            self.0.retain(|t| Some(*t) != m);
        }
        fn view(&self, env: &Env) -> El<Option<usize>> {
            let t = &env.theme;
            let tab = |i: &usize| row().key(format!("tab{i}")).w(120.0).p(8.0).child(text(format!("Tab {i}"))).on_middle_press(Some(*i));
            let off = row().key("off").w(120.0).p(8.0).child(text("Off")).on_middle_press(Some(1)).disabled(true);
            let menu = ui::button(t, "Menu", None).popup(Side::Below, || col().size(80.0, 40.0).child(text("Here")));
            col().child(row().children(self.0.iter().map(tab))).child(off).child(menu)
        }
    }
    let mut s = everglass::test(Tabs(vec![1, 2, 3]));
    let tabs = |s: &mut everglass::agent::Session| (1..4).filter(|i| s.find(&format!("#tab{i}")).is_ok()).collect::<Vec<_>>();
    assert!(s.look().contains("[takes a middle-click]"), "{}", s.look());
    s.click("#tab1").unwrap();
    s.step("middle-click #off").unwrap();
    assert_eq!(tabs(&mut s), [1, 2, 3], "the main button is for something else");
    // Let go on another one.
    let [a, b] = ["#tab1", "#tab2"].map(|k| s.find(k).unwrap().rect.center());
    s.app().handle(Input::Middle { at: a, down: true });
    s.app().handle(Input::Middle { at: b, down: false });
    assert_eq!(tabs(&mut s), [1, 2, 3]);
    s.step("middle-click #tab2").unwrap();
    assert_eq!(tabs(&mut s), [1, 3]);
    s.click("\"Menu\"").unwrap();
    s.app().handle(Input::Middle { at: a, down: true });
    s.app().handle(Input::Middle { at: a, down: false });
    assert_eq!(tabs(&mut s), [1, 3], "a menu is in front");
}

#[test]
fn row_numbers_stay_in_sight_while_columns_go_by() {
    struct Sheet;
    impl App for Sheet {
        type Msg = usize;
        fn update(&mut self, _: usize, _: &mut Cx<usize>) {}
        fn view(&self, env: &Env) -> El<usize> {
            let fill = env.theme.background;
            let rows = feed(500, 24.0, move |r| {
                let number = row().key(format!("n{r}")).w(40.0).h(24.0).fixed().fill(fill).child(text(r.to_string())).stays_at_start();
                let cell = |c: usize| row().key(format!("c{r}-{c}")).w(100.0).h(24.0).fixed().child(text(format!("{r}/{c}"))).on_press(c);
                row().key(format!("r{r}")).child(number).children((0..20).map(cell))
            });
            let sheet = col().key("sheet").w(400.0).h(300.0).border(1.0, env.theme.border).scroll_x();
            row().p(50.0).child(sheet.child(rows.key("rows").w(2040.0).fixed().h(298.0)))
        }
    }
    let mut s = everglass::test(Sheet);
    let at = |s: &mut everglass::agent::Session, k: &str| s.find(k).unwrap().rect;
    assert_eq!((at(&mut s, "#n3").x0, at(&mut s, "#c3-0").x0), (51.0, 91.0));
    let over = at(&mut s, "#n3").center();
    s.app().handle(Input::Wheel { at: over, by: everglass::Vec2::new(130.0, 0.0), unit: everglass::WheelUnit::Pixels });
    assert_eq!((at(&mut s, "#n3").x0, at(&mut s, "#c3-0").x0), (51.0, -39.0), "the number stays, the cell goes");
    // What goes by is behind it: neither seen nor pressed.
    let cell = at(&mut s, "#c3-1");
    assert!(cell.x0 < 91.0 && cell.x1 > 91.0, "{cell}");
    let lines = s.look();
    assert!(lines.contains("#n3"), "{lines}");
    let picture = |s: &mut everglass::agent::Session| {
        let p = s.picture();
        let row = (over.y as usize * p.width as usize + 51) * 4;
        p.rgba[row..row + 36 * 4].to_vec()
    };
    let seen = picture(&mut s);
    s.app().handle(Input::Wheel { at: over, by: everglass::Vec2::new(47.0, 0.0), unit: everglass::WheelUnit::Pixels });
    assert_eq!(picture(&mut s), seen, "nothing shines through");
    // Also in rows that come into sight later.
    s.step("row #rows 300").unwrap();
    assert_eq!(at(&mut s, "#n299").x0, 51.0);
}

#[test]
fn from_right_to_left_they_stay_on_the_right() {
    struct Line;
    impl App for Line {
        type Msg = ();
        fn update(&mut self, _: (), _: &mut Cx<()>) {}
        fn view(&self, env: &Env) -> El<()> {
            let name = row().key("name").w(40.0).h(20.0).fixed().fill(env.theme.background).stays_at_start();
            let cells = (0..10).map(|i| row().key(format!("c{i}")).w(100.0).h(20.0).fixed());
            let all = col().key("box").w(300.0).scroll_x().child(row().w(1040.0).fixed().child(name).children(cells));
            row().p(50.0).child(all)
        }
    }
    let mut s = everglass::test(Line);
    s.set("rtl").unwrap();
    for by in [0.0, -200.0, -9000.0] {
        let at = s.find("#box").unwrap().rect;
        s.app().handle(Input::Wheel { at: at.center(), by: everglass::Vec2::new(by, 0.0), unit: everglass::WheelUnit::Pixels });
        let (name, first) = (s.find("#name").unwrap().rect, s.find("#c0").unwrap().rect);
        let own = first.x1 + 40.0;
        assert_eq!(name.x1, own.min(at.x1), "{name} {first} {at}");
    }
    let (at, first) = (s.find("#box").unwrap().rect, s.find("#c0").unwrap().rect);
    assert!(first.x1 > at.x1 + 100.0, "it did scroll: {first} {at}");
    assert_eq!(s.find("#c9").unwrap().rect.x0, at.x0, "up to its end");
}

#[test]
fn code_starts_on_the_left_in_an_app_from_right_to_left() {
    struct Code;
    impl App for Code {
        type Msg = ();
        fn update(&mut self, _: (), _: &mut Cx<()>) {}
        fn view(&self, env: &Env) -> El<()> {
            let words = text("let a = 1; ".repeat(20)).cells().key("words");
            let block = row().cells().key("block").w(300.0).scroll_x().child(words.fixed());
            row().p(50.0).fill(env.theme.background).child(block)
        }
    }
    let mut s = everglass::test(Code);
    s.set("rtl").unwrap();
    let (block, words) = (s.find("#block").unwrap().rect, s.find("#words").unwrap().rect);
    assert_eq!(words.x0, block.x0);
    let by = everglass::Vec2::new(9000.0, 0.0);
    s.app().handle(Input::Wheel { at: block.center(), by, unit: everglass::WheelUnit::Pixels });
    assert_eq!(s.find("#words").unwrap().rect.x1, block.x1, "up to its end");
}
