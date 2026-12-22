//! Where things end up.

use everglass::prelude::*;

struct Page;

impl App for Page {
    type Msg = ();
    fn update(&mut self, (): (), _: &mut Cx<()>) {}
    fn view(&self, _: &Env) -> El<()> {
        let cell = |k: &str| row().key(k).h(20.0);
        col()
            .w(400.0)
            .h(400.0)
            .align(Align::Stretch)
            .child(
                grid_of(&[Track::Px(50.0), Track::Share(1.0), Track::Share(2.0), Track::Fit])
                    .fixed()
                    .child(cell("a"))
                    .child(cell("b"))
                    .child(cell("c"))
                    .child(cell("d").w(20.0)),
            )
            .child(row().fixed().h(40.0).w_full().child(cell("half").w_part(0.5)).child(cell("rest").share(1.0)))
            .child(
                row()
                    .key("box")
                    .fixed()
                    .h(50.0)
                    .ps(30.0)
                    .pe(5.0)
                    .child(cell("in").w(10.0).margin(0.0, 0.0, 0.0, 7.0))
                    .child(cell("next").w(10.0)),
            )
            .child(row().fixed().h(20.0).child(cell("one").share(1.0)).child(cell("three").share(3.0)))
    }
}

#[test]
fn shares_columns_and_sides() {
    let mut s = everglass::test(Page);
    for (rtl, set) in [(false, "size 400x400"), (true, "rtl")] {
        s.set(set).unwrap();
        let mut at = |k: &str| {
            let r = s.find(&format!("#{k}")).unwrap().rect;
            // From the side reading starts.
            let x = if rtl { 400.0 - r.x1 } else { r.x0 };
            (x, r.width())
        };
        assert_eq!([at("a"), at("b"), at("c"), at("d")], [(0.0, 50.0), (50.0, 110.0), (160.0, 220.0), (380.0, 20.0)], "{rtl}");
        assert_eq!([at("half"), at("rest")], [(0.0, 200.0), (200.0, 200.0)], "{rtl}");
        assert_eq!([at("in"), at("next")], [(37.0, 10.0), (47.0, 10.0)], "{rtl}");
        assert_eq!([at("one"), at("three")], [(0.0, 100.0), (100.0, 300.0)], "{rtl}");
    }
}

/// What the app draws is given by the test.
struct Shows(fn() -> El<()>);

impl App for Shows {
    type Msg = ();
    fn update(&mut self, (): (), _: &mut Cx<()>) {}
    fn view(&self, _: &Env) -> El<()> {
        // The outermost box always fills the window.
        col().child((self.0)())
    }
}

#[test]
fn text_and_pictures_with_room_inside_are_as_tall_as_what_is_in_them() {
    let words = "forty letters in a row that have to wrap";
    for wide in 200..420 {
        let mut s = everglass::test(Shows(|| {
            let words = "forty letters in a row that have to wrap";
            let own = text(words).key("own").mono().px(12.0).py(8.0).border(1.0, Color::BLACK);
            let around = col().key("around").align(Align::Stretch).px(12.0).py(8.0).border(1.0, Color::BLACK).child(text(words).mono());
            col().w_full().align(Align::Stretch).child(own.fixed()).child(around.fixed())
        }));
        s.set(&format!("size {wide}x400")).unwrap();
        assert_eq!(s.find("#own").unwrap().rect.height(), s.find("#around").unwrap().rect.height(), "{wide} wide: {words}");
        assert!(s.audit().iter().all(|f| f.rule != Rule::CutText), "{wide} wide: {:#?}", s.audit());
    }
    let mut s = everglass::test(Shows(|| {
        let picture = Image::from_rgba(100, 50, vec![0; 20_000]).unwrap();
        col().w(220.0).align(Align::Stretch).child(image(&picture).key("picture").label("Nothing").fixed().p(10.0))
    }));
    assert_eq!(s.find("#picture").unwrap().rect.height(), 120.0);
}

#[test]
fn lines_reach_the_end_of_the_longest_and_of_the_box() {
    let page = || {
        let line = |k: &str, words: String| row().key(k).fixed().child(text(words).mono().no_wrap());
        let lines = |a: &str, b: &str| {
            col().w_content().align(Align::Stretch).child(line(a, "short".into())).child(line(b, "a long line ".repeat(20)))
        };
        let few = |k: &str| col().w_content().align(Align::Stretch).child(line(k, "short".into()));
        col()
            .w(300.0)
            .align(Align::Stretch)
            .child(row().fixed().scroll_x().child(lines("a", "b")))
            .child(col().fixed().scroll_x().child(lines("c", "d")))
            .child(row().fixed().scroll_x().child(few("e")))
            .child(col().fixed().scroll_x().child(few("f")))
    };
    let mut s = everglass::test(Shows(page));
    let mut at = |k: &str| s.find(&format!("#{k}")).unwrap().rect;
    for (short, long) in [("a", "b"), ("c", "d")] {
        assert!(at(long).width() > 1000.0 && at(long).height() < 30.0, "{}", at(long));
        assert_eq!(at(short).width(), at(long).width());
    }
    assert_eq!((at("e").width(), at("f").width()), (300.0, 300.0));
}

#[test]
fn control_and_tab_are_the_apps_own_also_from_a_field() {
    #[derive(Default)]
    struct Tabs(i32, String);
    #[derive(Clone)]
    enum Msg {
        Go(i32),
        Typed(String),
    }
    impl App for Tabs {
        type Msg = Msg;
        fn update(&mut self, m: Msg, _: &mut Cx<Msg>) {
            match m {
                Msg::Go(by) => self.0 += by,
                Msg::Typed(s) => self.1 = s,
            }
        }
        fn key(&self, key: &Key, mods: Mods) -> Option<Msg> {
            (*key == Key::Tab && mods.ctrl).then_some(Msg::Go(if mods.shift { -1 } else { 1 }))
        }
        fn view(&self, _: &Env) -> El<Msg> {
            let field = input(&self.1).key("field").label("Field").on_input(Msg::Typed);
            let many = input(&self.1).key("many").label("Many").multiline().on_input(Msg::Typed);
            let code = code(self.1.clone()).key("code").label("Code").h(60.0).on_input(Msg::Typed);
            col().w_full().align(Align::Stretch).child(text(self.0.to_string()).key("at")).child(field).child(many).child(code)
        }
    }
    let mut s = everglass::test(Tabs::default());
    for field in ["#field", "#many", "#code"] {
        s.click(field).unwrap();
        for (key, at) in [("ctrl+tab", "1"), ("ctrl+tab", "2"), ("ctrl+shift+tab", "1"), ("ctrl+shift+tab", "0")] {
            s.key(key).unwrap();
            assert_eq!(s.find("#at").unwrap().name, at, "{key} in {field}");
            let on = s.find(field).unwrap();
            assert!(on.focused && on.value.as_deref() == Some(""), "{key} moved the keyboard or typed: {on}");
        }
    }
}
