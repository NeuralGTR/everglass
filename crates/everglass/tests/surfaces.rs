//! What a box looks like at its edge and through it, and how large a drawing is when the pointer is on it.

use everglass::agent::Session;
use everglass::prelude::*;
use everglass::{Point, Size};

#[derive(Default)]
struct Drop {
    asks: bool,
    blurs: bool,
    wide: bool,
    at: Option<(Point, Size)>,
}

#[derive(Clone)]
enum Msg {
    Ask(bool),
    Wide,
    At(Option<(Point, Size)>),
}

impl App for Drop {
    type Msg = Msg;
    fn update(&mut self, m: Msg, _: &mut Cx<Msg>) {
        match m {
            Msg::Ask(yes) => self.asks = yes,
            Msg::Wide => self.wide = true,
            Msg::At(at) => self.at = at,
        }
    }
    fn key(&self, key: &Key, _: Mods) -> Option<Msg> {
        (*key == Key::Char('w')).then_some(Msg::Wide)
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let t = &env.theme;
        let sharp = col().key("sharp").w(60.0).h(60.0).fill(Color::BLACK);
        let place = col().key("place").w(200.0).h(100.0).radius(12.0).border(2.0, t.text).dashed(8.0, 6.0);
        let chart =
            canvas(|_| ()).key("chart").label("Chart").w(if self.wide { 300.0 } else { 200.0 }).h(80.0).p(10.0).on_point_in(Msg::At);
        let told = self.at.map_or("nowhere".into(), |(p, s)| format!("{} {} of {} {}", p.x, p.y, s.width, s.height));
        let page = col()
            .p(20.0)
            .gap(20.0)
            .child(ui::button(t, "Ask", Msg::Ask(true)))
            .child(sharp)
            .child(place)
            .child(chart)
            .child(text(told).key("told"));
        let dialog = self.asks.then(|| {
            let d = ui::dialog(t, "Sure?", Msg::Ask(false), text("It can't be undone."));
            if self.blurs { d.glass(16.0) } else { d }
        });
        stack().w_full().h_full().fill(t.background).child(page).maybe(dialog)
    }
}

/// How bright the pixels are along a line to the right, from this place.
fn along(s: &mut Session, x: f64, y: f64, n: usize) -> Vec<u8> {
    let p = s.picture();
    let wide = p.width as usize;
    let scale = p.width as f64 / 1100.0;
    (0..n).map(|k| p.rgba[((y * scale) as usize * wide + (x * scale) as usize + k) * 4]).collect()
}

#[test]
fn a_dialog_can_blur_what_is_behind_it() {
    let edge = |blurs| {
        let mut s = everglass::test(Drop { blurs, ..Drop::default() });
        s.click("button \"Ask\"").unwrap();
        let r = s.find("#sharp").unwrap().rect;
        // Across the right edge of the black box.
        let line = along(&mut s, r.x1 - 6.0, r.center().y, 12);
        line.windows(2).map(|w| w[1].abs_diff(w[0])).max().unwrap()
    };
    let (sharp, soft) = (edge(false), edge(true));
    assert!(sharp > 100, "{sharp}");
    assert!(soft < sharp / 3, "{soft} of {sharp}");
}

#[test]
fn a_dashed_border_has_gaps() {
    let mut s = everglass::test(Drop::default());
    let r = s.find("#place").unwrap().rect;
    let line = along(&mut s, r.x0 + 20.0, r.y0 + 1.0, 160);
    let changes = line.windows(2).filter(|w| (w[0] < 128) != (w[1] < 128)).count();
    // A piece and a gap are 14 long.
    assert!((20..=25).contains(&changes), "{changes}");
}

#[test]
fn a_chart_learns_how_large_it_is_with_the_pointer() {
    let mut s = everglass::test(Drop::default());
    let told = |s: &mut Session| s.find("#told").unwrap().name;
    s.step("point #chart 60 40").unwrap();
    // Both without its padding of 10.
    assert_eq!(told(&mut s), "50 30 of 180 60");
    // It grows under the pointer, which stays where it is.
    s.key("w").unwrap();
    assert_eq!(told(&mut s), "50 30 of 280 60");
    s.step("hover #sharp").unwrap();
    assert_eq!(told(&mut s), "nowhere");
}

struct Shows(fn(&Env) -> El<()>);

impl App for Shows {
    type Msg = ();
    fn update(&mut self, _: (), _: &mut Cx<()>) {}
    fn view(&self, env: &Env) -> El<()> {
        (self.0)(env)
    }
}

const RED: Color = Color::from_rgba8(255, 0, 0, 255);

/// How many pixels in a box are much more red than anything else.
fn red(s: &mut Session, r: everglass::Rect) -> usize {
    let p = s.picture();
    let at = |x: usize, y: usize| &p.rgba[(y * p.width as usize + x) * 4..][..3];
    let all = (r.y0 as usize..r.y1 as usize).flat_map(|y| (r.x0 as usize..r.x1 as usize).map(move |x| (x, y)));
    all.filter(|(x, y)| at(*x, *y)[0] > 150 && at(*x, *y)[1] < 100).count()
}

#[test]
fn a_field_and_the_box_around_it_show_that_the_keyboard_is_there() {
    let mut s = everglass::test(Shows(|env| {
        let field = |k: &'static str| input("").key(k).label(k).w(150.0).p(4.0).on_input(|_| ());
        let own = field("own").border(2.0, Color::BLACK).focus_border(RED);
        let around = row().key("around").p(8.0).border(2.0, Color::BLACK).focus_border(RED).child(field("in"));
        col().fill(env.theme.background).p(20.0).gap(20.0).align(Align::Start).child(own).child(around).child(field("other"))
    }));
    let seen = |s: &mut Session| ["#own", "#around"].map(|k| s.find(k).unwrap().rect).map(|r| red(s, r) > 300);
    assert_eq!(seen(&mut s), [false, false]);
    for (field, want) in [("#own", [true, false]), ("#in", [false, true]), ("#other", [false, false])] {
        let before = s.find("#around").unwrap().rect;
        s.click(field).unwrap();
        assert_eq!(seen(&mut s), want, "{field}");
        assert_eq!(s.find("#around").unwrap().rect, before, "nothing moves");
    }
}

#[test]
fn a_placeholder_has_the_colour_it_is_given() {
    let mut s = everglass::test(Shows(|env| {
        let field = |k: &'static str| input("").key(k).label(k).placeholder("Write something").w(200.0).font_size(20.0);
        col().fill(env.theme.background).p(20.0).child(field("plain")).child(field("red").placeholder_color(RED))
    }));
    let [plain, colored] = ["#plain", "#red"].map(|k| s.find(k).unwrap().rect).map(|r| red(&mut s, r));
    assert!(plain == 0 && colored > 50, "{plain} {colored}");
}

#[test]
fn what_scrolls_can_do_without_a_bar() {
    let mut s = everglass::test(Shows(|env| {
        let line = |k: &'static str| {
            let parts = (0..9).map(|_| row().size(80.0, 40.0).fixed());
            row().key(k).label(k).w(300.0).h(60.0).scroll_x().children(parts)
        };
        col().fill(env.theme.background).p(20.0).child(line("bar")).child(line("none").no_bar())
    }));
    s.set("bars").unwrap();
    let mut drawn = |k: &str| {
        let r = s.find(k).unwrap().rect;
        let p = s.picture();
        let one = |x: f64, y: f64| p.rgba[(y as usize * p.width as usize + x as usize) * 4];
        (one(r.x0 + 20.0, r.y1 - 5.0), one(r.x0 + 20.0, r.y0 + 5.0))
    };
    let (with, without) = (drawn("#bar"), drawn("#none"));
    assert!(with.0 != with.1 && without.0 == without.1, "{with:?} {without:?}");
}

#[test]
fn a_long_menu_fits_beside_its_box_and_scrolls() {
    let mut s = everglass::test(Shows(|_| {
        let menu = || {
            let rows = (0..60).map(|i| text(format!("Model {i}")).h(30.0).fixed().key(format!("m{i}")));
            col().key("menu").w(200.0).max_h(544.0).child(text("Models").key("title")).child(col().key("rows").scroll().children(rows))
        };
        let button = text("Model").key("open").popup(Side::Above, menu).popup_beside("composer").popup_fits();
        let composer = row().key("composer").w(400.0).h(100.0).child(button);
        col().w_full().h_full().child(col().grow()).child(composer).child(row().h(40.0).fixed())
    }));
    for (height, tall) in [(500.0, 346.0), (400.0, 246.0), (900.0, 544.0)] {
        s.set(&format!("size 700x{height}")).unwrap();
        if s.find("#menu").is_err() {
            s.click("#open").unwrap();
        }
        let (menu, composer) = (s.find("#menu").unwrap().rect, s.find("#composer").unwrap().rect);
        assert_eq!((menu.height(), composer.y0 - menu.y1), (tall, 6.0), "at {height}: {menu} {composer}");
        assert!(menu.y0 >= 8.0);
        let rows = s.find("#rows").unwrap().rect;
        assert!(rows.y1 <= menu.y1 && rows.height() > 100.0, "{rows}");
    }
}
