//! Opens a real window whose title bar the app draws, and says when it is as large as the screen and when it no longer is. A
//! script moves the mouse to its button for maximizing.

use std::cell::Cell;

use everglass::Point;
use everglass::prelude::*;

#[derive(Default)]
struct Trial {
    was: Cell<Option<bool>>,
}

impl App for Trial {
    type Msg = ();
    fn start(&mut self, cx: &mut Cx<()>) {
        cx.after(60.0, ());
    }
    fn update(&mut self, _: (), cx: &mut Cx<()>) {
        cx.quit();
    }
    fn merged_title_bar(&self) -> bool {
        true
    }
    fn first_window(&self) -> Window {
        Window { at: Some(Point::new(120.0, 90.0)), ..Window::new("", "Layouts", 500.0, 300.0) }
    }
    fn view(&self, env: &Env) -> El<()> {
        if self.was.replace(Some(env.maximized)) != Some(env.maximized) {
            println!("maximized {}", env.maximized);
        }
        col().w_full().h_full().fill(env.theme.background).child(row().h(48.0).fixed().moves_window())
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    everglass::run("Layouts", Trial::default())
}
