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
