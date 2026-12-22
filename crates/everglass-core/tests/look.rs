//! What an app says about its own look reaches the screen.

use everglass_core::{
    Align, App, Cx, Drive, El, Env, Fonts, Input, Mods, Op, Paint, PaintMode, Point, Rect, Runtime, Size, Span, Theme, col, rich, row, text,
};
use peniko::Color;

const INK: Color = Color::from_rgba8(1, 2, 3, 255);
const FILL: Color = Color::from_rgba8(240, 1, 1, 255);
const EDGE: Color = Color::from_rgba8(200, 1, 1, 255);

struct Page(Vec<Span>);

impl App for Page {
    type Msg = ();
    fn update(&mut self, (): (), _: &mut Cx<()>) {}
    fn view(&self, _: &Env) -> El<()> {
        let page = col()
            .w(300.0)
            .align(Align::Stretch)
            .child(row().key("top").h(50.0).w(300.0).moves_window().child(row().key("button").size(40.0, 40.0).on_press(())))
            .child(rich(self.0.clone()))
            .child(text("End"));
        // The first element always fills the window.
        row().align(Align::Start).child(page)
    }
    fn theme(&self, dark: bool) -> Theme {
        Theme { text: INK, ..if dark { Theme::dark() } else { Theme::light() } }
    }
}

fn boxes(spans: Vec<Span>) -> (Vec<Rect>, f32) {
    let mut rt = Runtime::new(Page(spans), Env::default(), Fonts::Bundled);
    let drawing = rt.paint(PaintMode::Screen);
    let chips = drawing.iter().filter_map(|op| match op {
        Op::Stroke { rect, color, .. } if *color == EDGE => Some(*rect),
        _ => None,
    });
    let chips = chips.collect();
    let wide = drawing.iter().find_map(|op| match op {
        Op::Words(w) => {
            let mut end = 0.0_f32;
            w.each(|run| end = run.glyphs.iter().fold(end, |far, g| far.max(g.1)), |_, _| {});
            Some(end)
        }
        _ => None,
    });
    (chips, wide.unwrap_or_default())
}

#[test]
fn an_apps_theme_is_there_in_light_and_dark() {
    let mut rt = Runtime::new(Page(vec![Span::new("a")]), Env::default(), Fonts::Bundled);
    assert_eq!((rt.env().theme.text, rt.env().theme.dark), (INK, false));
    rt.set_env(Env { dark: true, ..Env::default() });
    assert_eq!((rt.env().theme.text, rt.env().theme.dark), (INK, true));
}

#[test]
fn a_chip_is_one_box_with_room_around_its_words() {
    let line = |code: Span| vec![Span::new("Call "), code, Span::new(" first")];
    let (none, plain) = boxes(line(Span::new("total()").mono()));
    let (one, chipped) = boxes(line(Span::new("total()").mono().chip(FILL, EDGE)));
    assert!(none.is_empty());
    assert_eq!(one.len(), 1, "one box, whatever runs its letters are in: {one:?}");
    // Smaller letters, and 5 of room on each side.
    assert!(chipped != plain && one[0].x0 > 20.0 && one[0].width() > 40.0, "{one:?}");
}

#[test]
fn a_chip_over_two_lines_is_a_box_on_each() {
    let long = "a_name_that_is_much_too_long_for_one_line_of_this_page";
    let (all, _) = boxes(vec![Span::new(long).mono().chip(FILL, EDGE)]);
    assert!(all.len() > 1 && all.windows(2).all(|w| w[1].y0 > w[0].y0), "{all:?}");
}

#[test]
fn the_top_edge_moves_the_window_but_its_buttons_dont() {
    let mut rt = Runtime::new(Page(vec![Span::new("a")]), Env::default(), Fonts::Bundled);
    assert!(rt.moves_window(Point::new(200.0, 25.0)));
    assert!(!rt.moves_window(Point::new(20.0, 25.0)), "the button");
    assert!(!rt.moves_window(Point::new(200.0, 60.0)), "below it");
}

/// Looks as its user chose, or as the system does.
struct Chooses(Option<bool>);

impl App for Chooses {
    type Msg = Option<bool>;
    fn update(&mut self, m: Option<bool>, _: &mut Cx<Option<bool>>) {
        self.0 = m;
    }
    fn theme(&self, dark: bool) -> Theme {
        if self.0.unwrap_or(dark) { Theme::dark() } else { Theme::light() }
    }
    fn view(&self, env: &Env) -> El<Option<bool>> {
        let choice = |key: &str, m| text(key).key(key).on_press(m);
        let all = [choice("dark", Some(true)), choice("light", Some(false)), choice("system", None)];
        col().w_full().h_full().fill(env.theme.background).children(all)
    }
}

#[test]
fn a_look_chosen_in_the_app_shows_at_once_and_the_systems_comes_back() {
    let mut rt = Runtime::new(Chooses(None), Env::default(), Fonts::Bundled);
    let choose = |rt: &mut Runtime<Chooses>, key: &str| {
        let at = rt.nodes().into_iter().find(|n| n.key.as_deref() == Some(key)).unwrap().rect.center();
        rt.handle(Input::Down { at, clicks: 1, mods: Mods::default() });
        rt.handle(Input::Up(at));
    };
    let shows = |rt: &mut Runtime<Chooses>| {
        let back = rt.paint(PaintMode::Shared).into_iter().find_map(|op| match op {
            Op::Fill { paint: Paint::Solid(c), .. } => Some(c),
            _ => None,
        });
        back == Some(Theme::dark().background)
    };
    for system in [false, true] {
        // As a window does it: from what there is.
        rt.set_env(Env { dark: system, ..rt.env().clone() });
        for (key, dark) in [("dark", true), ("system", system), ("light", false), ("dark", true), ("system", system)] {
            choose(&mut rt, key);
            rt.set_env(Env { size: Size::new(500.0 + rt.env().size.width % 7.0, 400.0), ..rt.env().clone() });
            assert_eq!(shows(&mut rt), dark, "{key} on a system that is {}", if system { "dark" } else { "light" });
        }
    }
    choose(&mut rt, "light");
    choose(&mut rt, "dark");
    assert!(shows(&mut rt), "without a new size");
}

/// Rows that are kept, with everything that could go wrong around them.
struct Keeps {
    rows: Vec<(u32, u32)>,
    ink: Color,
    late: bool,
    keep: bool,
}

#[derive(Clone)]
enum Change {
    Add(u32),
    Remove(usize),
    Bump(usize),
    Swap(usize, usize),
    Ink(Color),
    Late(bool),
}

impl App for Keeps {
    type Msg = Change;
    fn update(&mut self, m: Change, _: &mut Cx<Change>) {
        match m {
            Change::Add(id) => self.rows.insert(0, (id, 0)),
            Change::Remove(i) => drop(self.rows.remove(i)),
            Change::Bump(i) => self.rows[i].1 += 1,
            Change::Swap(a, b) => self.rows.swap(a, b),
            Change::Ink(c) => self.ink = c,
            Change::Late(on) => self.late = on,
        }
    }
    fn view(&self, _: &Env) -> El<Change> {
        let line = |id: u32, n: u32| {
            let words = rich(vec![Span::new(format!("row {id} is {n} ")), Span::new("more").link("https://example.com")]);
            row().p(4.0).fill(EDGE).child(words).child(text("bump").key("bump").on_press(Change::Bump(0)))
        };
        let list = self.rows.iter().fold(col().scroll().h(200.0).align(Align::Stretch).color(self.ink), |list, (id, n)| {
            let made = || line(*id, *n);
            if self.keep { list.keep(id.to_string(), n, made) } else { list.child(made().key(id.to_string())) }
        });
        col().when(self.late, |c| c.child(text("Above"))).child(list.key("list"))
    }
}

#[test]
fn what_is_kept_looks_and_works_as_if_it_was_made_again() {
    let app = |keep| Keeps { rows: (0..30).map(|i| (i, 0)).collect(), ink: INK, late: false, keep };
    let start = |keep| Runtime::new(app(keep), Env::default(), Fonts::Bundled);
    let (mut kept, mut plain) = (start(true), start(false));
    let see = |rt: &mut Runtime<Keeps>| {
        let all: Vec<_> = rt.nodes().into_iter().map(|n| (n.name, n.key, n.rect, n.role)).collect();
        // Two layouts of the same text aren't equal, but they are of one place.
        (all, format!("{:?}", rt.paint(PaintMode::Screen)), rt.audit().len())
    };
    let wide = |w: f64| Env { size: Size::new(w, 500.0), ..Env::default() };
    type Step = Box<dyn Fn(&mut Runtime<Keeps>)>;
    let steps: Vec<Step> = vec![
        Box::new(|rt| rt.send(Change::Bump(3))),
        Box::new(|rt| rt.send(Change::Add(99))),
        Box::new(|rt| rt.send(Change::Swap(1, 7))),
        Box::new(|rt| rt.send(Change::Remove(4))),
        Box::new(|rt| rt.send(Change::Late(true))),
        Box::new(|rt| {
            rt.handle(Input::Wheel { at: Point::new(20.0, 60.0), by: (0.0, 90.0).into(), unit: everglass_core::WheelUnit::Pixels })
        }),
        Box::new(|rt| rt.send(Change::Ink(FILL))),
        Box::new(move |rt| rt.set_env(wide(120.0))),
        Box::new(|rt| rt.send(Change::Bump(0))),
        Box::new(|rt| rt.set_env(Env { right_to_left: true, ..rt.env().clone() })),
        Box::new(|rt| rt.send(Change::Bump(5))),
        Box::new(|rt| rt.send(Change::Late(false))),
        Box::new(|rt| rt.handle(Input::Down { at: Point::new(60.0, 10.0), clicks: 1, mods: Mods::default() })),
        Box::new(|rt| rt.handle(Input::Up(Point::new(60.0, 10.0)))),
    ];
    assert_eq!(see(&mut kept), see(&mut plain));
    for (i, step) in steps.iter().enumerate() {
        step(&mut kept);
        step(&mut plain);
        assert_eq!(see(&mut kept), see(&mut plain), "after step {i}");
    }
}

#[test]
#[should_panic(expected = "it shows something else than before")]
fn what_keep_was_not_told_of_is_found() {
    struct Forgets(u32);
    impl App for Forgets {
        type Msg = ();
        fn update(&mut self, (): (), _: &mut Cx<()>) {
            self.0 += 1;
        }
        fn view(&self, _: &Env) -> El<()> {
            col().keep("one", (), || text(format!("{}", self.0)))
        }
    }
    let mut rt = Runtime::new(Forgets(0), Env::default(), Fonts::Bundled);
    rt.nodes();
    rt.send(());
    rt.nodes();
}

/// Kept in one that is kept, and one of them somewhere else for a while.
#[test]
fn kept_in_kept() {
    struct Nests(u32, u32, bool);
    impl App for Nests {
        type Msg = u8;
        fn update(&mut self, m: u8, _: &mut Cx<u8>) {
            match m {
                0 => self.0 += 1,
                1 => self.1 += 1,
                _ => self.2 = !self.2,
            }
        }
        fn view(&self, _: &Env) -> El<u8> {
            let inner = |i: u32| {
                let n = if i == 1 { self.0 } else { 0 };
                move |c: El<u8>| c.keep(format!("inner {i}"), n, || text(format!("inner {i} is {n}")))
            };
            let outer = || (0..3).fold(col().child(text(format!("outer is {}", self.1))), |c, i| inner(i)(c));
            let page = col().keep("outer", (self.0, self.1), outer);
            if self.2 { inner(2)(page) } else { page }
        }
    }
    let mut rt = Runtime::new(Nests(0, 0, false), Env::default(), Fonts::Bundled);
    let words = |rt: &mut Runtime<Nests>| rt.nodes().into_iter().map(|n| n.name).filter(|n| n.contains(" is ")).collect::<Vec<_>>();
    for m in [9, 0, 1, 2, 9, 1, 2, 0, 2, 2, 1] {
        if m < 3 {
            rt.send(m);
        }
        let now = words(&mut rt);
        assert_eq!(now.iter().filter(|n| n.starts_with("inner 1 is ")).count(), 1, "{now:?}");
        assert!(now.len() == 4 || now.len() == 5 && now[4] == "inner 2 is 0", "{now:?}");
    }
    assert_eq!(words(&mut rt)[..3], ["outer is 3", "inner 0 is 0", "inner 1 is 2"]);
}
