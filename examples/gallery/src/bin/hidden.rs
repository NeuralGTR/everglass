//! Shows a real window and hides it right after, again and again. What the system still tells of it then, such as that it
//! has the keyboard, must not make the app believe that it is back.

use everglass::prelude::*;

/// So long the window is seen, in seconds.
const SEEN: [f64; 8] = [0.001, 0.003, 0.006, 0.012, 0.025, 0.05, 0.1, 0.3];
const ROUNDS: usize = 3 * SEEN.len();
/// So long it is hidden: longer than macOS may take for it.
const AWAY: f64 = 1.4;

#[derive(Default)]
struct Hidden {
    round: usize,
    hidden: bool,
    wrong: usize,
}

#[derive(Clone, Debug)]
enum Msg {
    Hide,
    Look,
    Back,
    Late,
}

impl App for Hidden {
    type Msg = Msg;
    fn start(&mut self, cx: &mut Cx<Msg>) {
        cx.after(60.0, Msg::Late);
        cx.after(1.0, Msg::Hide);
    }
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Hide => {
                self.hidden = true;
                cx.hide();
                cx.after(AWAY, Msg::Look);
            }
            Msg::Back => self.hidden = false,
            Msg::Look if self.round > ROUNDS => {
                println!("It is hidden and comes back, {} of {} times wrong.", self.wrong, ROUNDS + 1);
                std::process::exit(i32::from(self.wrong > 0 || self.hidden));
            }
            Msg::Look => {
                if !self.hidden {
                    self.wrong += 1;
                    println!("It believes that it is back, though it was hidden, in round {}", self.round);
                }
                self.hidden = true;
                cx.show();
                self.round += 1;
                // The last time it stays.
                let last = self.round > ROUNDS;
                cx.after(if last { 0.5 } else { SEEN[self.round % SEEN.len()] }, if last { Msg::Look } else { Msg::Hide });
            }
            Msg::Late => {
                println!("It doesn't work: it still runs after 60 seconds");
                std::process::exit(1);
            }
        }
    }
    fn came_back(&self) -> Option<Msg> {
        Some(Msg::Back)
    }
    fn first_window(&self) -> Window {
        Window::new("", "Hidden", 420.0, 300.0)
    }
    fn view(&self, _: &Env) -> El<Msg> {
        col().p(20.0).child(text("Now you see me"))
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    everglass::run("Hidden", Hidden::default())
}
