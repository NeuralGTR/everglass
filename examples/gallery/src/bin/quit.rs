//! Asks once before it quits, whoever wants it to.

use everglass::prelude::*;

#[derive(Default)]
struct Asks {
    asked: bool,
}

#[derive(Clone)]
enum Msg {
    There,
    Leaving,
}

impl App for Asks {
    type Msg = Msg;
    fn start(&mut self, cx: &mut Cx<Msg>) {
        cx.after(1.0, Msg::There);
    }
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::There => println!("The window is there"),
            Msg::Leaving if self.asked => {
                println!("Asked again");
                cx.quit();
            }
            Msg::Leaving => {
                println!("Asked first");
                self.asked = true;
            }
        }
    }
    fn closing(&self) -> Option<Msg> {
        Some(Msg::Leaving)
    }
    fn view(&self, env: &Env) -> El<Msg> {
        let words = if self.asked { "Quit once more to leave." } else { "Quit me." };
        col().w_full().h_full().center().fill(env.theme.background).child(text(words))
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    everglass::run("Quit", Asks::default())
}
