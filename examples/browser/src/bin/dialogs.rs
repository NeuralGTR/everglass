//! A page that wants to hold the app up: with `alert`, `confirm` and `prompt`, by asking whether it may be left, and by opening
//! another app. Nothing of that may stop anything, also where no one sees the page. Ends with an error otherwise. CI runs it on
//! each system.

use everglass::prelude::*;

/// A program that hangs is ended after so many seconds. It isn't less: the first web view on a new Windows machine alone took 51.
const LATE: f64 = 150.0;

const FIRST: &str = r#"<!doctype html><title>First</title><body style="margin: 0"><div id="at" style="height: 300px">Press</div><script>
const say = t => window.ipc.postMessage(t);
addEventListener("beforeunload", e => { e.preventDefault(); e.returnValue = "Stay?"; });
document.getElementById("at").onclick = () => {
  const said = [alert("Look"), confirm("Really?"), prompt("Your name?", "None")];
  say("answers " + said.map(String).join(" "));
  location.href = "mailto:someone@example.com";
  setTimeout(() => say("still here"), 1000);
};
</script>"#;

/// What has to happen, in this order.
const WANTED: [&str; 5] = ["first", "answers", "mail", "still here", "second"];

#[derive(Default)]
struct Dialogs(Vec<&'static str>);

#[derive(Clone)]
enum Msg {
    Page(WebEvent),
    Late,
}

impl App for Dialogs {
    type Msg = Msg;

    fn start(&mut self, cx: &mut Cx<Msg>) {
        cx.after(LATE, Msg::Late);
    }

    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        let what = match m {
            Msg::Late => {
                eprintln!("Only this in {LATE} seconds: {:?}", self.0);
                std::process::exit(1);
            }
            Msg::Page(e) => {
                println!("{e:?}");
                match e {
                    WebEvent::Title(t) if t == "Second" => "second",
                    WebEvent::Loaded if self.0.is_empty() => {
                        cx.web("page", WebDo::Press { x: 50.0, y: 50.0, clicks: 1 });
                        "first"
                    }
                    WebEvent::Message { text, .. } if text == "answers undefined false null" => "answers",
                    WebEvent::Refused(WebAsk::Go(url)) if url == "mailto:someone@example.com" => "mail",
                    WebEvent::Message { text, .. } if text == "still here" => {
                        cx.web("page", WebDo::Go("https://second.example/".into()));
                        "still here"
                    }
                    WebEvent::Message { text, .. } => {
                        eprintln!("The page got: {text}");
                        std::process::exit(1);
                    }
                    // It was left, which is all that counts.
                    WebEvent::Unreachable { url, .. } if url.starts_with("https://second.example") => "second",
                    _ => return,
                }
            }
        };
        self.0.push(what);
        if self.0 == WANTED {
            println!("The page held nothing up.");
            cx.quit();
        }
    }

    fn view(&self, env: &Env) -> El<Msg> {
        let page = Web::html(FIRST).messages().unseen(400.0, 300.0);
        let page = page.allow(|ask| matches!(ask, WebAsk::Go(url) if url.starts_with("https://second.example")));
        let page = web(page).key("page").label("Page").size(0.0, 0.0).on_web(Msg::Page);
        col().w_full().h_full().center().fill(env.theme.background).child(text("A page wants to be answered.")).child(page)
    }

    fn first_window(&self) -> Window {
        Window::new("", "Dialogs", 500.0, 200.0)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    everglass::run("Dialogs", Dialogs::default())
}
