//! Draws in the place of its title bar with a top row of its own height, and changes as the lines it reads say. On macOS
//! `.github/scripts/buttons.swift` looks from outside whether the system's buttons stay in the middle of that row.

use everglass::Size;
use everglass::prelude::*;

struct Buttons {
    height: Option<f64>,
    zoom: f64,
    title: &'static str,
    fixed: bool,
    second: bool,
}

#[derive(Clone)]
enum Msg {
    Read(String),
    Closed,
}

impl App for Buttons {
    type Msg = Msg;
    fn start(&mut self, cx: &mut Cx<Msg>) {
        let to = cx.proxy();
        std::thread::spawn(move || std::io::stdin().lines().map_while(Result::ok).all(|line| to.send(Msg::Read(line))));
    }
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        let Msg::Read(line) = m else {
            self.second = false;
            return;
        };
        match line.as_str() {
            "title" => self.title = "Another title",
            "fixed" => self.fixed = true,
            "loose" => self.fixed = false,
            "second" => self.second = true,
            "zoom" => self.zoom = 1.25,
            "usual" => self.height = None,
            "quit" => cx.quit(),
            height => self.height = Some(height.parse().expect("a height")),
        }
    }
    fn merged_title_bar(&self) -> bool {
        true
    }
    fn title_bar_height(&self) -> Option<f64> {
        self.height
    }
    fn zoom(&self) -> f64 {
        self.zoom
    }
    fn first_window(&self) -> Window {
        Window::new("", self.title, 700.0, 400.0).resizable(!self.fixed)
    }
    fn closed(&self, _: &str) -> Option<Msg> {
        Some(Msg::Closed)
    }
    fn windows(&self) -> Vec<Window> {
        self.second.then(|| Window::new("second", "Second", 500.0, 300.0)).into_iter().collect()
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let (t, room) = (&env.theme, env.title_room);
        // In full screen there are none.
        assert!(room == Size::ZERO || self.height.is_none_or(|h| (h - room.height).abs() < 0.01), "{room:?}");
        let bar = row().key("bar").w_full().h(room.height.max(20.0) as f32).fixed().fill(t.surface).moves_window();
        let bar = bar.child(row().w(room.width as f32).fixed()).child(text(format!("{} high", room.height)));
        col().w_full().h_full().fill(t.background).child(bar)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    everglass::run("Buttons", Buttons { height: Some(64.0), zoom: 1.0, title: "Buttons", fixed: false, second: false })
}
