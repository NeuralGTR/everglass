//! Opens a real window with a page in it and checks that the two understand each other, and that the page gets nothing else.
//! Ends with an error when something is missing. CI runs it on each system.

use everglass::prelude::*;

const HTML: &str = r##"<title>A page</title><body><script>
addEventListener("everglass", e => {
  window.ipc.postMessage("heard " + e.detail);
  window.open("https://window.example/");
  setTimeout(() => location.href = "https://elsewhere.example/", 100);
});
const size = () => window.ipc.postMessage("size " + innerWidth + "x" + innerHeight);
addEventListener("resize", size);
size();
</script>"##;

/// What has to happen.
const WANTED: [&str; 7] = ["title", "loaded", "size", "heard", "window", "refused", "again"];

#[derive(Default)]
struct Pages {
    seen: Vec<&'static str>,
    covered: bool,
}

#[derive(Clone)]
enum Msg {
    Page(WebEvent),
    Uncover,
    Late,
}

impl App for Pages {
    type Msg = Msg;

    fn start(&mut self, cx: &mut Cx<Msg>) {
        cx.after(30.0, Msg::Late);
    }

    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        let what = match m {
            Msg::Late => {
                let missing: Vec<_> = WANTED.iter().filter(|w| !self.seen.contains(w)).collect();
                eprintln!("Missing after 30 seconds: {missing:?}");
                std::process::exit(1);
            }
            Msg::Uncover => {
                self.covered = false;
                return cx.web("page", WebDo::Say("again".into()));
            }
            Msg::Page(e) => {
                println!("{e:?}");
                match e {
                    WebEvent::Title(t) if t == "A page" => "title",
                    WebEvent::Loaded if !self.seen.contains(&"loaded") => {
                        cx.web("page", WebDo::Say("\"<ü>\"".into()));
                        "loaded"
                    }
                    WebEvent::Message { text, .. } if text == "size 400x300" => "size",
                    WebEvent::Message { text, .. } if text == "heard \"<ü>\"" => "heard",
                    WebEvent::Message { text, .. } if text == "heard again" => "again",
                    WebEvent::Window(url) if url == "https://window.example/" => "window",
                    WebEvent::Refused(WebAsk::Go(url)) if url == "https://elsewhere.example/" && !self.seen.contains(&"refused") => {
                        // The page goes away behind something and comes back as it was.
                        self.covered = true;
                        cx.after(0.5, Msg::Uncover);
                        "refused"
                    }
                    WebEvent::Failed(why) => {
                        eprintln!("{why}");
                        std::process::exit(1);
                    }
                    _ => return,
                }
            }
        };
        self.seen.push(what);
        if WANTED.iter().all(|w| self.seen.contains(w)) {
            println!("The page works.");
            cx.quit();
        }
    }

    fn view(&self, env: &Env) -> El<Msg> {
        let page = web(Web::html(HTML).messages()).key("page").label("Page").size(400.0, 300.0).on_web(Msg::Page);
        let cover = self.covered.then(|| text("In front").absolute(Some(20.0), None, None, Some(20.0)).p(8.0).fill(env.theme.raised));
        stack().fill(env.theme.background).child(col().p(40.0).child(page)).maybe(cover)
    }

    fn first_window(&self) -> Window {
        Window::new("", "Pages", 600.0, 420.0)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    everglass::run("Pages", Pages::default())
}
