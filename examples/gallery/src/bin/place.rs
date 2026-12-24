//! Asks the system for real where the user is, and says what it told. With a word, such as `Found`, it fails when the answer
//! doesn't begin like that.

use everglass::prelude::*;

struct Where(String);

#[derive(Clone)]
enum Msg {
    There(Located),
    Late,
}

impl App for Where {
    type Msg = Msg;
    fn start(&mut self, cx: &mut Cx<Msg>) {
        cx.locate("here", Msg::There);
        // The user may be asked first.
        cx.after(40.0, Msg::Late);
    }
    fn update(&mut self, m: Msg, _: &mut Cx<Msg>) {
        let told = match m {
            Msg::There(place) => format!("{place:?}"),
            Msg::Late => "Nothing in 40 seconds".into(),
        };
        println!("{told}");
        std::process::exit(i32::from(told.starts_with("Nothing") || !told.starts_with(&self.0)));
    }
    fn view(&self, env: &Env) -> El<Msg> {
        col().w_full().h_full().center().fill(env.theme.background).child(text("Where are you?"))
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    everglass::run("Where", Where(std::env::args().nth(1).unwrap_or_default()))
}
