use everglass_core::{Drive, Input, Point, Vec2, WheelUnit};
use winit::event::TouchPhase;

/// Turns one finger into presses and scrolling. A finger that moves scrolls, and what it threw keeps going.
#[derive(Default)]
pub(crate) struct Touches {
    finger: Option<Finger>,
    thrown: Option<Thrown>,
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
                    app.handle(Input::Down { at: p, clicks: 1, shift: false });
                }
                self.finger = Some(Finger { id, from: p, last: p, at: now, speed: Vec2::ZERO, scrolling: false, drags, since: now });
            }
            (TouchPhase::Moved, Some(f)) if f.id == id && f.drags => app.handle(Input::Move(p)),
            (TouchPhase::Ended | TouchPhase::Cancelled, Some(f)) if f.id == id && f.drags => {
                app.handle(Input::Up(p));
                app.handle(Input::Leave);
                self.finger = None;
            }
            // One that rested on something that can be carried picks it up.
            (TouchPhase::Moved, Some(f)) if f.id == id && !f.scrolling && now - f.since > HOLD && app.carries(f.from) => {
                f.drags = true;
                app.handle(Input::Down { at: f.from, clicks: 1, shift: false });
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
                } else if !f.scrolling {
                    app.handle(Input::Down { at: p, clicks: 1, shift: false });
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
