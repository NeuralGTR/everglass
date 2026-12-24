//! Scrolling to where the app wants something, wrapped words that take their room, and rows that light up as one.

use everglass::prelude::*;

#[derive(Clone, Copy, Debug)]
enum Msg {
    Tab(usize, Reveal),
    Line(usize, Reveal),
    Row(usize, Reveal),
}

struct Page;

impl App for Page {
    type Msg = Msg;
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Tab(i, how) => cx.reveal_as(format!("tab {i}"), how),
            Msg::Line(i, how) => cx.reveal_as(format!("line {i}"), how),
            Msg::Row(i, how) => cx.reveal_row_as("rows", i, how),
        }
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let (middle, glide) = (Reveal::new().middle().middle_across(), Reveal::new().middle().gliding());
        let go = |name: &str, m| ui::button(&env.theme, name, m).fixed();
        let tab = |i: usize| text(format!("{i}")).key(format!("tab {i}")).w(50.0).h(20.0).fixed();
        let line = |i: usize| text(format!("Line {i}")).key(format!("line {i}")).h(20.0).fixed();
        let words = |i: usize| text(format!("Row {i} {}", "and more ".repeat(i % 60))).key(format!("row {i}"));
        col()
            .w_full()
            .h_full()
            .align(Align::Stretch)
            .child(
                row_of([
                    go("Tab", Msg::Tab(10, middle)),
                    go("First tab", Msg::Tab(0, middle)),
                    go("Tab seen", Msg::Tab(11, Reveal::new())),
                    go("Line", Msg::Line(50, middle)),
                    go("Line slowly", Msg::Line(50, glide)),
                    go("Row", Msg::Row(300, middle)),
                    go("Row slowly", Msg::Row(300, glide)),
                ])
                .fixed(),
            )
            .child(row().key("tabs").scroll_x().fixed().w(200.0).children((0..20).map(tab)))
            .child(col().key("lines").scroll().fixed().h(200.0).w(300.0).children((0..100).map(line)))
            .child(feed(400, 30.0, words).key("rows").h(200.0).w(300.0).fixed())
    }
}

fn row_of(all: [El<Msg>; 7]) -> El<Msg> {
    row().children(all)
}

/// How far the middle of the one is from the middle of the other: to the right, and down.
fn off(s: &mut everglass::agent::Session, one: &str, of: &str) -> (f64, f64) {
    let (a, b) = (s.find(one).unwrap().rect.center(), s.find(of).unwrap().rect.center());
    (a.x - b.x, a.y - b.y)
}

#[test]
fn goes_to_the_middle() {
    for set in ["no rtl", "rtl"] {
        let mut s = everglass::test(Page);
        s.set("size 900x700").unwrap();
        s.set(set).unwrap();
        let page = s.find("#lines").unwrap().rect;
        s.click("button \"Tab\"").unwrap();
        assert_eq!(off(&mut s, "#tab 10", "#tabs").0, 0.0, "{set}");
        // What is there already stays, unless it is to be in the middle.
        s.click("button \"Tab seen\"").unwrap();
        assert_eq!(off(&mut s, "#tab 10", "#tabs").0, 0.0, "{set}");
        // The first can't go further than the start.
        s.click("button \"First tab\"").unwrap();
        let (tab, tabs) = (s.find("#tab 0").unwrap().rect, s.find("#tabs").unwrap().rect);
        assert_eq!(if set == "rtl" { tabs.x1 - tab.x1 } else { tab.x0 - tabs.x0 }, 0.0, "{set}");
        s.click("button \"Line\"").unwrap();
        assert_eq!(off(&mut s, "#line 50", "#lines").1, 0.0, "{set}");
        assert_eq!(s.find("#lines").unwrap().rect, page, "{set}");
        // Rows around it that were never seen are taller than was thought.
        s.click("button \"Row\"").unwrap();
        assert!(off(&mut s, "#row 300", "#rows").1.abs() <= 1.0, "{set}: {:?}", off(&mut s, "#row 300", "#rows"));
    }
}

#[test]
fn glides_there_and_stops_for_the_user() {
    use everglass_core::{Input, Vec2, WheelUnit};
    for (button, what, of) in [("Line slowly", "#line 50", "#lines"), ("Row slowly", "#row 300", "#rows")] {
        let mut s = everglass::test(Page);
        s.set("size 900x700").unwrap();
        let at = s.find(&format!("button \"{button}\"")).unwrap().rect.center();
        let press = |s: &mut everglass::agent::Session| {
            s.app().handle(Input::Down { at, clicks: 1, mods: Mods::default() });
            s.app().handle(Input::Up(at));
        };
        press(&mut s);
        assert!(s.app().animating(), "{what}");
        let mut now = s.app().now();
        let mut frames = 0;
        while s.app().animating() {
            now += 1.0 / 60.0;
            s.app().tick(now);
            frames += 1;
            assert!(frames < 200, "{what} never comes to rest");
        }
        assert!(frames > 10, "{what} took {frames} frames");
        assert!(off(&mut s, what, of).1.abs() <= 1.0, "{what}: {:?}", off(&mut s, what, of));

        // Someone who scrolls has the last word.
        let inside = s.find(of).unwrap().rect.center();
        s.app().handle(Input::Wheel { at: inside, by: Vec2::new(0.0, -100_000.0), unit: WheelUnit::Pixels });
        press(&mut s);
        now += 0.05;
        s.app().tick(now);
        assert!(s.app().animating(), "{what}");
        s.app().handle(Input::Wheel { at: inside, by: Vec2::new(0.0, 5.0), unit: WheelUnit::Pixels });
        assert!(!s.app().animating(), "{what} goes on");

        // With less motion it goes at once.
        s.set("still").unwrap();
        press(&mut s);
        assert!(!s.app().animating(), "{what}");
        assert!(off(&mut s, what, of).1.abs() <= 1.0, "{what}");
    }
}

struct Shows(fn() -> El<()>);

impl App for Shows {
    type Msg = ();
    fn update(&mut self, (): (), _: &mut Cx<()>) {}
    fn view(&self, _: &Env) -> El<()> {
        col().child((self.0)())
    }
}

#[test]
fn wrapped_words_can_take_the_whole_width() {
    let mut s = everglass::test(Shows(|| {
        let words = |words: &'static str, wide: bool| text(words).when(wide, El::wrap_wide);
        let own = |key: &str, what, wide| words(what, wide).key(key).max_w(290.0).px(12.0);
        let boxed = |key: &str, what, wide| col().key(key).max_w(290.0).px(12.0).child(words(what, wide));
        let long = "incomprehensibilities incomprehensibilities incomprehensibilities";
        col().w(343.0).align(Align::End).children([
            own("as is", long, false),
            own("wide", long, true),
            boxed("box as is", long, false),
            boxed("box wide", long, true),
            own("short", "Hello", true),
            own("own lines", "Hello\nyou", true),
        ])
    }));
    let mut wide = |k: &str| s.find(&format!("#{k}")).unwrap().rect.width();
    assert_eq!((wide("wide"), wide("box wide")), (290.0, 290.0));
    assert!(wide("as is") < 200.0, "{}", wide("as is"));
    assert_eq!(wide("as is"), wide("box as is"));
    assert!(wide("short") < 100.0);
    assert_eq!(wide("short"), wide("own lines"));
}

#[test]
fn cells_light_up_with_their_row() {
    const PLAIN: Color = Color::from_rgb8(200, 0, 0);
    const LIT: Color = Color::from_rgb8(0, 200, 0);
    let mut s = everglass::test(Shows(|| {
        let line = |key: &str| {
            let cell = |k: &str| row().key(format!("{key} {k}")).w(50.0).h(20.0).fill(PLAIN).group_hover_fill(LIT);
            row().key(key).group().child(cell("a")).child(row().child(cell("b")))
        };
        col().child(line("one")).child(line("two"))
    }));
    let colours = |s: &mut everglass::agent::Session| {
        let picture = s.picture();
        ["one a", "one b", "two a", "two b"].map(|k| {
            let at = s.find(&format!("#{k}")).unwrap().rect.center();
            let i = (at.y as usize * usize::from(picture.width) + at.x as usize) * 4;
            picture.rgba[i..i + 3].to_vec()
        })
    };
    let (plain, lit) = (vec![200, 0, 0], vec![0, 200, 0]);
    assert_eq!(colours(&mut s), [plain.clone(), plain.clone(), plain.clone(), plain.clone()]);
    let at = s.find("#one b").unwrap().rect.center();
    s.app().handle(everglass_core::Input::Move(at));
    s.settle();
    assert_eq!(colours(&mut s), [lit.clone(), lit, plain.clone(), plain]);
}
