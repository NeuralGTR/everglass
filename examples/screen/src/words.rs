//! How the two programs talk about the mouse and the keyboard: a line for each thing.

use everglass::prelude::*;
use everglass::{Button, Input, Point, Vec2, WheelUnit};

fn held(m: Mods) -> u8 {
    u8::from(m.shift) | u8::from(m.ctrl) << 1 | u8::from(m.alt) << 2 | u8::from(m.meta) << 3
}

fn named(k: &Key) -> String {
    match k {
        Key::Char(' ') => "space".into(),
        Key::Char(c) => c.to_string(),
        Key::F(n) => format!("f{n}"),
        k => format!("{k:?}").to_lowercase(),
    }
}

/// None for what the other program needn't know.
pub fn write(e: &LiveEvent) -> Option<String> {
    let button = |b: &Button| match b {
        Button::Main => "main",
        Button::Other => "other",
        Button::Middle => "middle",
        Button::Back => "back",
        Button::Forward => "forward",
    };
    Some(match e {
        LiveEvent::Size { width, height, scale } => format!("size {width} {height} {scale}"),
        LiveEvent::Focus(on) => format!("focus {}", u8::from(*on)),
        LiveEvent::Moved { at, .. } => format!("move {} {}", at.x, at.y),
        LiveEvent::Left => "left".into(),
        LiveEvent::Pressed { at, button: b, clicks, mods } => format!("down {} {} {} {clicks} {}", button(b), at.x, at.y, held(*mods)),
        LiveEvent::Released { at, button: b, .. } => format!("up {} {} {}", button(b), at.x, at.y),
        LiveEvent::Wheel { at, by, unit, .. } => {
            let by = if *unit == WheelUnit::Lines { *by * 40.0 } else { *by };
            format!("wheel {} {} {} {}", at.x, at.y, by.x, by.y)
        }
        LiveEvent::Key { key, down, mods, .. } => format!("key {} {} {}", u8::from(*down), held(*mods), named(key)),
        LiveEvent::Text(t) => format!("text {}", t.replace('\n', "\\n")),
        LiveEvent::Composing { text: t, .. } => format!("composing {}", t.replace('\n', " ")),
        LiveEvent::Mods(_) | LiveEvent::Ended(_) => return None,
    })
}

/// What the other program reads.
pub enum Told {
    Size(f64, f64, f64),
    Input(Input),
}

pub fn read(line: &str) -> Option<Told> {
    let (what, rest) = line.split_once(' ').unwrap_or((line, ""));
    let parts: Vec<&str> = rest.split(' ').collect();
    let n = |i: usize| parts.get(i)?.parse::<f64>().ok();
    let at = |i: usize| Some(Point::new(n(i)?, n(i + 1)?));
    let mods = |i: usize| {
        let m = parts.get(i)?.parse::<u8>().ok()?;
        Some(Mods { shift: m & 1 > 0, ctrl: m & 2 > 0, alt: m & 4 > 0, meta: m & 8 > 0 })
    };
    Some(Told::Input(match (what, parts[0]) {
        ("size", _) => return Some(Told::Size(n(0)?, n(1)?, n(2)?)),
        ("focus", on) => Input::Front(on == "1"),
        ("move", _) => Input::Move(at(0)?),
        ("left", _) => Input::Leave,
        ("down", "main") => Input::Down { at: at(1)?, clicks: n(3)? as u8, mods: mods(4)? },
        ("down", "other") => Input::Context(at(1)?),
        ("down", "middle") => Input::Middle { at: at(1)?, down: true },
        ("up", "main") => Input::Up(at(1)?),
        ("up", "other") => Input::ContextUp(at(1)?),
        ("up", "middle") => Input::Middle { at: at(1)?, down: false },
        ("wheel", _) => Input::Wheel { at: at(0)?, by: Vec2::new(n(2)?, n(3)?), unit: WheelUnit::Pixels },
        ("key", down) => {
            let (key, mods) = (Key::parse(parts.get(2)?)?.0, mods(1)?);
            // A letter comes again as text.
            match key {
                Key::Char(_) if !(mods.ctrl || mods.alt || mods.meta) => return None,
                key if down == "1" => Input::Key { key, mods },
                key => Input::KeyUp { key, mods },
            }
        }
        ("text", _) => Input::Text(rest.replace("\\n", "\n")),
        ("composing", _) => Input::Preedit { text: rest.into(), selected: None },
        _ => return None,
    }))
}
