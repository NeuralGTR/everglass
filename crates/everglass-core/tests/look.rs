//! What an app says about its own look reaches the screen.

use everglass_core::{Align, App, Cx, Drive, El, Env, Fonts, Op, PaintMode, Point, Rect, Runtime, Span, Theme, col, rich, row, text};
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
    rt.set_env(Env { theme: Theme::dark(), ..Env::default() });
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
