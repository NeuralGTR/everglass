//! The bars that say how far something is scrolled: seen while it scrolls, and gone a moment later.

use everglass::Rect;
use everglass::agent::Session;
use everglass::prelude::*;

/// Two boxes with more than fits, one down and one across. Nothing in them is drawn at their edges.
struct Page;

impl App for Page {
    type Msg = ();
    fn update(&mut self, (): (), _: &mut Cx<()>) {}
    fn view(&self, _: &Env) -> El<()> {
        let tall = |key: &str| col().key(key.to_owned()).scroll().w(200.0).h(100.0).fixed().child(col().h(400.0).fixed());
        let wide = row().key("wide").scroll_x().w(200.0).h(40.0).fixed().child(row().w(800.0).h(20.0).fixed());
        col().align(Align::Start).fill(Color::WHITE).child(tall("tall")).child(tall("bare").no_bar()).child(wide)
    }
}

/// How dark the darkest place in the box is, from 0 for white.
fn darkest(s: &mut Session, key: &str) -> u8 {
    let r: Rect = s.find(key).unwrap().rect;
    let p = s.picture();
    let scale = f64::from(u32::from(p.width)) / s.app().env().size.width;
    let at = |v: f64| (v * scale).round() as usize;
    let rows = at(r.y0)..at(r.y1);
    let inside = rows.flat_map(|y| (at(r.x0)..at(r.x1)).map(move |x| (y, x)));
    inside.map(|(y, x)| 255 - p.rgba[(y * usize::from(p.width) + x) * 4]).max().unwrap()
}

#[test]
fn a_bar_is_seen_while_it_scrolls_and_goes_a_moment_later() {
    let mut s = everglass::test(Page);
    assert_eq!(darkest(&mut s, "#tall"), 0, "nothing moved yet");
    s.scroll("#tall", 50.0).unwrap();
    let full = darkest(&mut s, "#tall");
    assert!(full > 20, "{full}");
    s.wait(0.8);
    s.scroll("#tall", 50.0).unwrap();
    s.wait(0.8);
    assert_eq!(darkest(&mut s, "#tall"), full, "it scrolled again in the meantime");
    s.wait(0.3);
    let less = darkest(&mut s, "#tall");
    assert!(0 < less && less < full, "{less} on its way from {full}");
    s.wait(0.3);
    assert_eq!(darkest(&mut s, "#tall"), 0);
    assert!(!s.app().animating() && s.app().next_timer().is_none(), "nothing keeps the window awake");
}

#[test]
fn each_box_has_its_own_and_one_without_stays_without() {
    let mut s = everglass::test(Page);
    s.scroll("#bare", 50.0).unwrap();
    assert_eq!((darkest(&mut s, "#bare"), darkest(&mut s, "#tall")), (0, 0));
    assert!(s.app().next_timer().is_none());
}

#[test]
fn with_less_motion_it_goes_at_once() {
    let mut s = everglass::test(Page);
    s.set("still").unwrap();
    s.scroll("#tall", 50.0).unwrap();
    s.wait(0.9);
    assert!(darkest(&mut s, "#tall") > 20);
    s.wait(0.15);
    assert_eq!(darkest(&mut s, "#tall"), 0);
}

#[test]
fn they_stay_where_the_system_keeps_them() {
    let mut s = everglass::test(Page);
    s.set("bars").unwrap();
    assert!(darkest(&mut s, "#tall") > 20 && darkest(&mut s, "#wide") > 20);
    assert_eq!(darkest(&mut s, "#bare"), 0);
    s.scroll("#tall", 50.0).unwrap();
    s.wait(3.0);
    assert!(darkest(&mut s, "#tall") > 20);
}
