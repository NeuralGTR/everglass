//! Drawings that stand in a line of text.

use everglass::agent::Session;
use everglass::prelude::*;
use everglass::{Point, Rect, Size};

const RED: Color = Color::from_rgb8(255, 0, 0);

struct Page {
    size: Size,
    depth: f64,
    label: &'static str,
    width: f32,
    secret: bool,
}

impl App for Page {
    type Msg = ();
    fn update(&mut self, (): (), _: &mut Cx<()>) {}
    fn view(&self, _: &Env) -> El<()> {
        let square = Span::drawn(self.label, self.size, self.depth, |pen| pen.fill(&pen.size.to_rect(), RED));
        let words = rich(vec![Span::new("The sum "), square, Span::new(" is known to all who read this.")]);
        let words = words.key("words").w(self.width).when(self.secret, |w| w.secret());
        col().align(Align::Start).p(20.0).gap(10.0).child(words).child(text("after").key("after"))
    }
}

fn page(size: (f64, f64), depth: f64, width: f32) -> Session {
    everglass::test(Page { size: size.into(), depth, label: "a + b", width, secret: false })
}

/// The box around everything red.
fn red(s: &mut Session) -> Option<Rect> {
    let p = s.picture();
    let mut out: Option<Rect> = None;
    for (i, _) in p.rgba.chunks(4).enumerate().filter(|(_, c)| c[0] > 200 && c[1] < 60 && c[2] < 60) {
        let at = Point::new((i % p.width as usize) as f64, (i / p.width as usize) as f64);
        let one = Rect::from_origin_size(at, (1.0, 1.0));
        out = Some(out.map_or(one, |r| r.union(one)));
    }
    out
}

#[test]
fn it_has_its_size_and_stands_on_the_line() {
    let mut s = page((30.0, 10.0), 0.0, 600.0);
    let flat = red(&mut s).unwrap();
    assert!(near(flat, 30.0, 10.0));
    let deep = red(&mut page((30.0, 10.0), 4.0, 600.0)).unwrap();
    assert_eq!((deep.x0, deep.y0), (flat.x0, flat.y0 + 4.0), "four of its ten are below the line");
    // A tall one makes room for itself.
    let high = |s: &mut Session| s.find("#words").unwrap().rect.height();
    let mut tall = page((30.0, 80.0), 30.0, 600.0);
    let r = red(&mut tall).unwrap();
    assert!(high(&mut tall) >= 80.0 && high(&mut s) < 40.0);
    assert!(tall.find("#words").unwrap().rect.contains_rect(r));
    assert!(tall.find("#after").unwrap().rect.y0 >= r.y1);
}

#[test]
fn it_breaks_into_lines_and_grows_with_the_text() {
    let one = red(&mut page((30.0, 10.0), 0.0, 600.0)).unwrap();
    let next = red(&mut page((30.0, 10.0), 0.0, 75.0)).unwrap();
    assert!(next.y0 > one.y0 + 10.0 && next.x0 < one.x0, "{one:?} {next:?}");
    let mut s = page((30.0, 10.0), 0.0, 600.0);
    s.set("text 2").unwrap();
    assert!(near(red(&mut s).unwrap(), 60.0, 20.0));
    s.set("text 1, rtl").unwrap();
    assert!(near(red(&mut s).unwrap(), 30.0, 10.0));
}

#[test]
fn it_says_its_label_and_is_copied_as_it() {
    let mut s = page((30.0, 10.0), 0.0, 600.0);
    assert_eq!(s.find("#words").unwrap().name, "The sum a + b is known to all who read this.");
    s.key("primary+a").unwrap();
    s.key("primary+c").unwrap();
    assert_eq!(s.copied(), "The sum a + b is known to all who read this.\nafter");
}

#[test]
fn a_secret_one_is_not_drawn_nor_said() {
    let mut s = everglass::test(Page { size: (30.0, 10.0).into(), depth: 0.0, label: "a + b", width: 600.0, secret: true });
    assert_eq!(red(&mut s), None);
    assert!(!s.look().contains("a + b"));
}

#[test]
fn one_without_a_label_is_found() {
    let mut s = everglass::test(Page { size: (30.0, 10.0).into(), depth: 0.0, label: "", width: 600.0, secret: false });
    assert!(s.audit().iter().any(|f| f.rule == Rule::NoName));
    assert!(page((30.0, 10.0), 0.0, 600.0).audit().is_empty());
}

/// Its edges may fall between two pixels.
fn near(r: Rect, w: f64, h: f64) -> bool {
    (r.width() - w).abs() <= 1.0 && (r.height() - h).abs() <= 1.0
}

struct Cut;

impl App for Cut {
    type Msg = ();
    fn update(&mut self, (): (), _: &mut Cx<()>) {}
    fn view(&self, _: &Env) -> El<()> {
        let square = |c: Color| Span::drawn("x", Size::new(10.0, 10.0), 0.0, move |pen| pen.fill(&pen.size.to_rect(), c));
        let long = "words that do not fit in the room there is ";
        rich(vec![square(Color::BLACK), Span::new(long), square(RED)]).w(150.0).cut(everglass::Cut::Start)
    }
}

#[test]
fn the_right_one_is_left_when_a_line_is_cut() {
    assert!(near(red(&mut everglass::test(Cut)).unwrap(), 10.0, 10.0));
}
