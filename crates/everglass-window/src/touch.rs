use everglass_core::{Drive, Input, Mods, Point, Vec2, WheelUnit};
use winit::event::TouchPhase;

/// Turns one finger into presses and scrolling. A finger that moves scrolls, and what it threw keeps going.
#[derive(Default)]
pub(crate) struct Touches {
    finger: Option<Finger>,
    thrown: Option<Thrown>,
    /// A second finger, and where it is: together they zoom.
    second: Option<(u64, Point)>,
}

struct Finger {
    id: u64,
    from: Point,
    last: Point,
    at: f64,
    speed: Vec2,
    scrolling: bool,
    /// It holds something that is dragged.
    drags: bool,
    /// It selects text, and gets the menu for that when it lets go.
    selects: bool,
    since: f64,
}

struct Thrown {
    from: Point,
    speed: Vec2,
    at: f64,
}

/// How far a finger may slip and still be pressing.
const SLIP: f64 = 8.0;

/// How long a finger rests to mean the other mouse button.
const HOLD: f64 = 0.5;

impl Touches {
    pub fn touch(&mut self, id: u64, phase: TouchPhase, p: Point, now: f64, app: &mut dyn Drive) {
        match (phase, &mut self.finger) {
            (TouchPhase::Started, None) => {
                self.thrown = None;
                let drags = app.drags(p);
                if drags {
                    app.handle(Input::Down { at: p, clicks: 1, mods: Mods::default() });
                }
                self.finger =
                    Some(Finger { id, from: p, last: p, at: now, speed: Vec2::ZERO, scrolling: false, drags, selects: false, since: now });
            }
            (TouchPhase::Started, Some(f)) if self.second.is_none() && !f.drags => {
                f.scrolling = true;
                self.second = Some((id, p));
            }
            (TouchPhase::Moved, Some(f)) if let Some((other, q)) = &mut self.second => {
                let (a, b) = (f.last, *q);
                match id {
                    id if id == f.id => f.last = p,
                    id if id == *other => *q = p,
                    _ => return,
                }
                let (was, is) = ((a - b).hypot().max(1.0), (f.last - *q).hypot().max(1.0));
                let (from, to) = (a.midpoint(b), f.last.midpoint(*q));
                app.handle(Input::Wheel { at: from, by: from - to, unit: WheelUnit::Pixels });
                app.handle(Input::Zoom { at: to, by: is / was });
            }
            (TouchPhase::Ended | TouchPhase::Cancelled, Some(_)) if self.second.is_some() => {
                // The finger that stays does nothing more until it is lifted.
                (self.finger, self.second) = (None, None);
            }
            (TouchPhase::Moved, Some(f)) if f.id == id && f.drags => app.handle(Input::Move(p)),
            (TouchPhase::Ended | TouchPhase::Cancelled, Some(f)) if f.id == id && f.drags => {
                app.handle(Input::Up(p));
                if f.selects {
                    app.handle(Input::Context(p));
                    app.handle(Input::ContextUp(p));
                }
                app.handle(Input::Leave);
                self.finger = None;
            }
            // One that rested on something that can be carried picks it up.
            (TouchPhase::Moved, Some(f)) if f.id == id && !f.scrolling && now - f.since > HOLD && app.carries(f.from) => {
                f.drags = true;
                app.handle(Input::Down { at: f.from, clicks: 1, mods: Mods::default() });
                app.handle(Input::Move(p));
            }
            // One that rested on a text selects it word by word.
            (TouchPhase::Moved, Some(f)) if f.id == id && !f.scrolling && now - f.since > HOLD && app.selects(f.from) => {
                (f.drags, f.selects) = (true, true);
                app.handle(Input::Down { at: f.from, clicks: 2, mods: Mods::default() });
                app.handle(Input::Move(p));
            }
            (TouchPhase::Moved, Some(f)) if f.id == id => {
                f.scrolling |= (p - f.from).hypot() > SLIP;
                if f.scrolling {
                    let by = f.last - p;
                    let dt = (now - f.at).max(0.001);
                    f.speed = f.speed * 0.6 + by / dt * 0.4;
                    app.handle(Input::Wheel { at: f.from, by, unit: WheelUnit::Pixels });
                    (f.last, f.at) = (p, now);
                }
            }
            (TouchPhase::Ended, Some(f)) if f.id == id => {
                if !f.scrolling && now - f.since > HOLD {
                    app.handle(Input::Context(p));
                    app.handle(Input::ContextUp(p));
                } else if !f.scrolling {
                    app.handle(Input::Down { at: p, clicks: 1, mods: Mods::default() });
                    app.handle(Input::Up(p));
                    app.handle(Input::Leave);
                } else if f.speed.hypot() > 60.0 && now - f.at < 0.1 {
                    self.thrown = Some(Thrown { from: f.from, speed: f.speed, at: now });
                }
                self.finger = None;
            }
            (TouchPhase::Cancelled, Some(f)) if f.id == id => self.finger = None,
            _ => {}
        }
    }

    pub fn coasting(&self) -> bool {
        self.thrown.is_some()
    }

    pub fn coast(&mut self, now: f64, app: &mut dyn Drive) {
        let Some(t) = &mut self.thrown else { return };
        let dt = (now - t.at).clamp(0.0, 0.1);
        t.at = now;
        // It loses the same share of its speed every second, whatever the frame rate.
        let left = (-4.0 * dt).exp();
        app.handle(Input::Wheel { at: t.from, by: t.speed * ((1.0 - left) / 4.0), unit: WheelUnit::Pixels });
        t.speed *= left;
        if t.speed.hypot() < 20.0 {
            self.thrown = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use everglass_core::{App, Cx, El, Env, Fonts, Runtime, col, row, text};

    use super::*;

    struct Page(f64);

    impl App for Page {
        type Msg = f64;
        fn update(&mut self, by: f64, _: &mut Cx<f64>) {
            self.0 *= by;
        }
        fn view(&self, env: &Env) -> El<f64> {
            let map = row().key("map").size(300.0, 300.0).fill(env.theme.surface).on_zoom(|z| z.by);
            col().child(map).child(text("some words to select").key("words"))
        }
    }

    fn app() -> Runtime<Page> {
        Runtime::new(Page(1.0), Env { touch: true, ..Env::default() }, Fonts::Bundled)
    }

    #[test]
    fn two_fingers_zoom_and_one_that_stays_does_nothing() {
        let (mut t, mut app) = (Touches::default(), app());
        let p = |x: f64| Point::new(x, 100.0);
        t.touch(1, TouchPhase::Started, p(100.0), 0.0, &mut app);
        t.touch(2, TouchPhase::Started, p(200.0), 0.1, &mut app);
        t.touch(2, TouchPhase::Moved, p(250.0), 0.2, &mut app);
        t.touch(1, TouchPhase::Moved, p(50.0), 0.3, &mut app);
        app.with_app(|a| assert!((a.0 - 2.0).abs() < 1e-9, "{}", a.0));
        t.touch(1, TouchPhase::Ended, p(50.0), 0.4, &mut app);
        t.touch(2, TouchPhase::Moved, p(290.0), 0.5, &mut app);
        t.touch(2, TouchPhase::Ended, p(290.0), 0.6, &mut app);
        app.with_app(|a| assert!((a.0 - 2.0).abs() < 1e-9, "{}", a.0));
    }

    #[test]
    fn a_finger_that_rests_selects_words_and_gets_the_menu() {
        let (mut t, mut app) = (Touches::default(), app());
        let r = app.nodes().into_iter().find(|n| n.key.as_deref() == Some("words")).unwrap().rect;
        let at = |x: f64| Point::new(x, r.center().y);
        t.touch(1, TouchPhase::Started, at(r.x0 + 3.0), 0.0, &mut app);
        t.touch(1, TouchPhase::Moved, at(r.x0 + 4.0), 0.6, &mut app);
        t.touch(1, TouchPhase::Moved, at(r.x0 + 60.0), 0.7, &mut app);
        t.touch(1, TouchPhase::Ended, at(r.x0 + 60.0), 0.8, &mut app);
        let copy = app.nodes().into_iter().find(|n| n.name == "Copy").expect("a menu").rect.center();
        t.touch(1, TouchPhase::Started, copy, 1.0, &mut app);
        t.touch(1, TouchPhase::Ended, copy, 1.1, &mut app);
        let copied = app.take_copied().unwrap();
        assert_eq!(copied, "some words");
    }
}
