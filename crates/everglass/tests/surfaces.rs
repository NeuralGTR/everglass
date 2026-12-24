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
