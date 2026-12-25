//! Two real programs: one shows the other's picture, and goes on when that one hangs or dies.

use everglass::agent::Session;
use everglass::prelude::*;
use everglass::{Input, Point};
use screen::Screen;

fn open() -> Session {
    let mut s = everglass::test(Screen::with(env!("CARGO_BIN_EXE_screen").into()));
    until(&mut s, |s| said(s).contains("Pressed 0") && !blank(s));
    s
}

fn said(s: &mut Session) -> String {
    s.find("#page").unwrap().value.unwrap_or_default()
}

fn blank(s: &mut Session) -> bool {
    let (p, scale) = (s.picture(), s.app().env().scale);
    let row = (45.0 * scale) as usize * p.width as usize * 4;
    let letters = &p.rgba[row..row + (300.0 * scale) as usize * 4];
    letters.as_chunks::<4>().0.iter().all(|c| *c == letters[..4])
}

fn until(s: &mut Session, there: impl Fn(&mut Session) -> bool) {
    let start = std::time::Instant::now();
    while !there(s) {
        assert!(start.elapsed().as_secs() < 30, "it didn't come:\n{}", s.look());
        s.wait(0.02);
    }
}

/// Presses one of the other program's buttons, which are in a row at the same height.
fn press(s: &mut Session, x: f64) {
    let y = 145.0;
    s.step(&format!("click-at #page {x} {y}")).unwrap();
}

#[test]
fn another_program_is_seen_pressed_and_typed_in() {
    let mut s = open();
    press(&mut s, 50.0);
    until(&mut s, |s| said(s).contains("Pressed 1"));
    s.step("click-at #page 60 90").unwrap();
    until(&mut s, |s| s.app().caret().is_some());
    let before = s.picture().rgba;
    s.type_text("Ada").unwrap();
    until(&mut s, |s| said(s).contains("Hello, Ada."));
    until(&mut s, |s| s.picture().rgba != before);
    s.key("backspace").unwrap();
    until(&mut s, |s| said(s).contains("Hello, Ad."));
    s.app().handle(Input::Preedit { text: "a".into(), selected: None });
    s.app().handle(Input::Preedit { text: String::new(), selected: None });
    s.app().handle(Input::Text("à".into()));
    until(&mut s, |s| said(s).contains("Hello, Adà."));
    s.step("point #page 60 90").unwrap();
    until(&mut s, |s| s.app().pointer() == Pointer::Text);
    s.set("size 500x400").unwrap();
    until(&mut s, |s| s.find("#page").is_ok_and(|n| n.rect.width() == 500.0) && said(s).contains("Adà"));
    assert!(s.audit().is_empty(), "{:?}", s.audit());
}

#[test]
fn one_that_dies_is_started_again() {
    let mut s = open();
    let waits = s.find("#state").unwrap().name;
    // It crashes by itself, and then someone kills it.
    for crash in [true, false] {
        if crash {
            press(&mut s, 226.0);
        } else {
            s.click("#kill").unwrap();
        }
        // One that is killed may be in the middle of a picture.
        let ends: &[&str] = &["The other program has ended.", "The other program ended in the middle of a picture."];
        let ends = if crash { &ends[..1] } else { ends };
        until(&mut s, |s| ends.contains(&s.find("#state").unwrap().name.as_str()));
        s.click("#again").unwrap();
        until(&mut s, |s| said(s).contains("Pressed 0"));
        assert_eq!(s.find("#state").unwrap().name, waits);
    }
    let mut s = everglass::test(Screen::with("/no/such/program".into()));
    until(&mut s, |s| s.find("#state").unwrap().name.contains("can't be started"));
}

#[test]
fn one_that_hangs_stops_no_one() {
    let mut s = open();
    press(&mut s, 130.0);
    s.wait(0.3);
    let start = std::time::Instant::now();
    // More than fits into the pipe between them.
    for k in 0..20_000 {
        s.app().handle(Input::Move(Point::new(f64::from(k % 300), 50.0)));
    }
    s.type_text("Are you there?").unwrap();
    s.picture();
    assert!(start.elapsed().as_secs() < 20);
    assert!(said(&mut s).contains("Pressed 0") && !said(&mut s).contains("Are"));
    s.click("#again").unwrap();
    until(&mut s, |s| said(s).contains("Pressed 0"));
    press(&mut s, 50.0);
    until(&mut s, |s| said(s).contains("Pressed 1"));
}
