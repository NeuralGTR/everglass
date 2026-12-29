//! Sends two notifications for real and waits until the second is pressed. Ends with an error when that isn't heard.

use everglass::prelude::*;

struct Notices;

#[derive(Clone)]
enum Msg {
    Pressed(u8),
    Late,
}

impl App for Notices {
    type Msg = Msg;
    fn start(&mut self, cx: &mut Cx<Msg>) {
        cx.notify_then("The first", "Not this one", Msg::Pressed(1));
        // The desktop shows both as they are written, also one that reads markup.
        cx.notify_then("The <second> & last", "Press <b>here</b> & now &lt;", Msg::Pressed(2));
        cx.after(40.0, Msg::Late);
    }
    fn update(&mut self, m: Msg, _: &mut Cx<Msg>) {
        let which = if let Msg::Pressed(n) = m { n } else { 0 };
        println!("Pressed: {which}");
        std::process::exit(i32::from(which != 2));
    }
    fn view(&self, env: &Env) -> El<Msg> {
        col().w_full().h_full().center().fill(env.theme.background).child(text("Press the second notification."))
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    everglass::run("Notices", Notices)
}
