//! Opens a real window on a desktop with Wayland and says what comes to it: its size and scale, and files that are held over it
//! and dropped. With a word in `END` it ends in that way: `close` as a user who closes the last window of an app that would
//! stay without one, or `panic`.

use everglass::prelude::*;

#[derive(Default)]
struct Trial {
    files: Vec<std::path::PathBuf>,
    over: bool,
}

#[derive(Clone, Debug)]
enum Msg {
    Over(bool),
    Files(Vec<std::path::PathBuf>),
    End,
    Close,
    Late,
}

impl App for Trial {
    type Msg = Msg;
    fn start(&mut self, cx: &mut Cx<Msg>) {
        cx.after(40.0, Msg::Late);
        if std::env::var_os("END").is_some() {
            cx.after(1.0, Msg::End);
        }
    }
    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        println!("{m:?}");
        match m {
            Msg::Over(yes) => self.over = yes,
            Msg::Files(files) => {
                self.files = files;
                cx.after(0.5, Msg::Close);
            }
            Msg::End if std::env::var("END").is_ok_and(|e| e == "panic") => panic!("as it was told"),
            Msg::End | Msg::Close => cx.hide_or_quit(),
            Msg::Late => {
                println!("It doesn't work: it still runs after 40 seconds");
                std::process::exit(1);
            }
        }
    }
    fn closing(&self) -> Option<Msg> {
        Some(Msg::Close)
    }
    fn merged_title_bar(&self) -> bool {
        true
    }
    fn first_window(&self) -> Window {
        Window::new("", "Trial", 400.0, 300.0)
    }
    fn view(&self, env: &Env) -> El<Msg> {
        println!("window {}x{} at {}, hides {}, buttons {}", env.size.width, env.size.height, env.scale, env.hides, env.title_end.width);
        let t = &env.theme;
        let place = col().key("place").w_full().grow().center().fill(if self.over { t.accent } else { t.raised });
        let place = place.on_files_over(Msg::Over).on_drop(Msg::Files).child(text("Drop files here"));
        col().w_full().h_full().fill(t.background).child(row().h(48.0).fixed().moves_window()).child(place)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    everglass::run("Trial", Trial::default())?;
    println!("It ended by itself.");
    Ok(())
}
