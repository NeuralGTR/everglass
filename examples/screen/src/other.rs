//! The other program. It has no window: it draws into memory, writes its pictures to where its output goes, and reads what
//! the mouse and the keyboard do. It happens to be made with Everglass too, but could be anything.

use std::io::{BufRead, Write};

use everglass::prelude::*;
use everglass::{Env, Frame, Order, Size};

use crate::words::{Told, read};

#[derive(Default)]
struct Page {
    name: String,
    pressed: u32,
}

#[derive(Clone)]
enum Msg {
    Named(String),
    Pressed,
    Hang,
    Crash,
}

impl App for Page {
    type Msg = Msg;
    fn update(&mut self, m: Msg, _: &mut Cx<Msg>) {
        match m {
            Msg::Named(n) => self.name = n,
            Msg::Pressed => self.pressed += 1,
            Msg::Hang => loop {
                std::thread::park();
            },
            Msg::Crash => std::process::exit(3),
        }
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let t = &env.theme;
        let hello = if self.name.is_empty() { "What is your name?".to_owned() } else { format!("Hello, {}.", self.name) };
        let buttons = row()
            .gap(8.0)
            .child(ui::button(t, format!("Pressed {}", self.pressed), Msg::Pressed).key("press"))
            .child(ui::button(t, "Hang", Msg::Hang).key("hang"))
            .child(ui::button(t, "Crash", Msg::Crash).key("crash"));
        col()
            .p(24.0)
            .gap(16.0)
            .fill(t.surface)
            .child(text(hello).key("hello").font_size(24.0))
            .child(input(&self.name).key("name").label("Name").h(40.0).p(10.0).radius(8.0).border(1.0, t.border).on_input(Msg::Named))
            .child(buttons)
    }
}

/// Runs until no one tells it anything any more.
pub fn run() -> std::io::Result<()> {
    let mut s = everglass::test(Page::default());
    let (mut to, mut beside) = (std::io::stdout().lock(), std::io::stderr().lock());
    let (mut last, mut said) = (Vec::new(), String::new());
    for line in std::io::stdin().lock().lines() {
        match read(&line?) {
            Some(Told::Size(w, h, scale)) => {
                let mut env = s.app().env().clone();
                (env.size, env.scale) = (Size::new(w / scale, h / scale), scale);
                s.app().set_env(env);
            }
            Some(Told::Input(i)) => s.app().handle(i),
            None => continue,
        }
        s.settle();
        let caret = s.app().caret().map(|r| format!(" {} {} {} {}", r.x0, r.y0, r.x1, r.y1)).unwrap_or_default();
        let pointer = match s.app().pointer() {
            Pointer::Hand => "hand",
            Pointer::Text => "text",
            _ => "arrow",
        };
        let names: Vec<String> = s.nodes().iter().filter(|n| n.key.is_some()).map(|n| n.name.clone()).collect();
        let now = format!("caret{caret}\npointer {pointer}\nsay {}\n", names.join(", "));
        if now != said {
            beside.write_all(now.as_bytes())?;
            said = now;
        }
        let p = s.picture();
        if p.rgba != last {
            let (w, h) = (u32::from(p.width), u32::from(p.height));
            Frame::write(&mut to, w, h, w as usize * 4, Order::Rgba, &p.rgba)?;
            last = p.rgba;
        }
    }
    Ok(())
}
