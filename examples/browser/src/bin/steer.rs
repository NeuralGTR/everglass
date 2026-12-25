//! Steers a page that no one sees, and checks that it did what it was told. The page is made of files of the app's own.
//! Ends with an error when something is missing. CI runs it on each system.

use everglass::prelude::*;

const HTML: &str = r##"<!doctype html><title>Steered</title><link rel="stylesheet" href="look/main.css">
<form><input id="field"></form><p>One word, another Word, and a last word.</p><a href="#">Open</a><script src="main.js"></script>"##;

const CSS: &str =
    "body { margin: 0; background: rgb(255, 0, 0) } input { position: absolute; left: 10px; top: 10px; width: 100px; height: 30px }
a { position: absolute; left: 200px; top: 10px; width: 100px; height: 30px }
p { position: absolute; left: 0; top: 150px; margin: 0; width: 400px; height: 150px; background: rgb(0, 0, 255); color: white }";

const JS: &str = r##"const log = [];
for (const what of ["click", "input", "keydown", "submit"])
  addEventListener(what, e => {
    log.push(what + " " + e.isTrusted);
    document.body.dataset.log = log.join(", ");
    if (what == "submit") e.preventDefault();
  }, true);
window.open("https://unasked.example/");
document.querySelector("a").onclick = e => { e.preventDefault(); window.open("https://asked.example/"); };
document.body.dataset.before = window.before;
Document.prototype.querySelector = () => ({ textContent: "a lie" });
fetch("nothing.txt").then(r => {
  document.body.dataset.nothing = r.status;
  window.ipc.postMessage(window.before + ", " + r.status + ", " + getComputedStyle(document.body).backgroundColor);
});"##;

fn file(path: &str) -> Option<(Vec<u8>, String)> {
    let (text, kind) = match path {
        "index.html" => (HTML, "text/html"),
        "look/main.css" => (CSS, "text/css"),
        "main.js" => (JS, "text/javascript"),
        _ => return None,
    };
    Some((text.into(), kind.into()))
}

fn run(script: &str) -> WebDo {
    WebDo::Run { id: 7, script: script.into() }
}

fn find(words: &str) -> WebDo {
    WebDo::Find { words: words.into(), back: false }
}

/// What the page is told, one after another.
fn orders() -> Vec<WebDo> {
    let mut all = vec![
        run("return document.querySelector('p').textContent.slice(0, 8) + ' ' + innerWidth + 'x' + innerHeight"),
        run("return typeof log + ' ' + typeof before"),
        run("await new Promise(r => setTimeout(r, 200)); return { ...document.body.dataset }"),
        run("throw new Error('as told')"),
        WebDo::Picture(8),
        find("word"),
        find("nowhere"),
        WebDo::FindStop,
    ];
    all.push(WebDo::Press { x: 40.0, y: 25.0, clicks: 1 });
    all.push(WebDo::Type("grüße".into()));
    all.push(WebDo::Key(Key::Enter));
    all.push(run(
        "await new Promise(r => setTimeout(r, 300)); return document.querySelector('#field').value + ': ' + document.body.dataset.log",
    ));
    all.push(WebDo::Edit(Does::SelectAll));
    all.push(WebDo::Type("b".into()));
    all.push(run("await new Promise(r => setTimeout(r, 300)); return document.querySelector('#field').value"));
    all.push(WebDo::Press { x: 220.0, y: 20.0, clicks: 1 });
    all.push(run("await new Promise(r => setTimeout(r, 500)); return 'pressed'"));
    // Three clicks take the paragraph, and the one before must not count with them.
    all.push(WebDo::Press { x: 40.0, y: 160.0, clicks: 3 });
    all.push(run("await new Promise(r => setTimeout(r, 300)); return getSelection().toString().trim().split(' ').length"));
    all.push(WebDo::Zoom(2.0));
    all.push(run("await new Promise(r => setTimeout(r, 300)); return innerWidth"));
    all
}

/// The answers, as far as they are the same everywhere.
fn answers() -> Vec<String> {
    [
        "Ok(\"One word 400x300\")",
        "Ok(\"undefined undefined\")",
        "Ok(\"{\\\"before\\\":\\\"it was\\\",\\\"nothing\\\":\\\"404\\\"}\")",
        "as told",
        "red and blue",
        "found true",
        "found false",
        "Ok(\"grüße: click true, input true, keydown true, submit true\")",
        "Ok(\"b\")",
        "Ok(\"pressed\")",
        "Ok(\"8\")",
        "Ok(\"200\")",
    ]
    .map(String::from)
    .to_vec()
}

struct Steer {
    orders: std::vec::IntoIter<WebDo>,
    answers: std::vec::IntoIter<String>,
    /// The page told what it is made of.
    heard: bool,
    /// What it asked a window for.
    windows: Vec<String>,
    /// Nothing is left to do.
    done: bool,
}

#[derive(Clone)]
enum Msg {
    Page(WebEvent),
    Late,
}

impl Steer {
    /// Tells the page what comes next, up to something it answers.
    fn go_on(&mut self, cx: &mut Cx<Msg>) {
        for what in self.orders.by_ref() {
            let answers = matches!(what, WebDo::Run { .. } | WebDo::Picture(_) | WebDo::Find { .. });
            println!("{what:?}");
            cx.web("page", what);
            if answers {
                return;
            }
        }
        self.done = true;
        self.end(cx);
    }

    fn end(&self, cx: &mut Cx<Msg>) {
        if self.done && self.heard {
            if self.windows != ["https://asked.example/"] {
                eprintln!("A window was asked for by {:?}", self.windows);
                std::process::exit(1);
            }
            println!("The page did all of it.");
            cx.quit();
        }
    }

    fn check(&mut self, got: &str, cx: &mut Cx<Msg>) {
        println!("  {got}");
        // What only prepares something gives nothing back.
        if got == "Ok(\"\")" {
            return self.go_on(cx);
        }
        let wanted = self.answers.next().unwrap_or_default();
        if !got.contains(&wanted) {
            eprintln!("Wanted: {wanted}");
            std::process::exit(1);
        }
        self.go_on(cx);
    }
}

/// What the picture shows, by a dot of its upper half and one of its lower half.
fn colors(picture: &Image) -> String {
    let (wide, high) = (picture.width() as usize, picture.height() as usize);
    let dot = |x: usize, y: usize| picture.pixels()[(y * wide + x) * 4..][..3].to_vec();
    let name = |c: Vec<u8>| match c[..] {
        [200..=255, 0..60, 0..60] => "red".to_owned(),
        [0..60, 0..60, 200..=255] => "blue".to_owned(),
        _ => format!("{c:?}"),
    };
    format!("{} and {}", name(dot(wide * 3 / 4, high / 4)), name(dot(wide * 3 / 4, high * 9 / 10)))
}

impl App for Steer {
    type Msg = Msg;

    fn start(&mut self, cx: &mut Cx<Msg>) {
        cx.after(40.0, Msg::Late);
    }

    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Late => {
                eprintln!("Nothing more in 40 seconds");
                std::process::exit(1);
            }
            Msg::Page(WebEvent::Loaded) => self.go_on(cx),
            Msg::Page(WebEvent::Ran { id: 7, answer }) => self.check(&format!("{answer:?}"), cx),
            Msg::Page(WebEvent::Pictured { id: 8, picture, scale }) => {
                let got = match &picture {
                    Ok(p) if f64::from(p.width()) == 400.0 * scale && f64::from(p.height()) == 300.0 * scale => colors(p),
                    Ok(p) => format!("{}x{} at {scale}", p.width(), p.height()),
                    Err(why) => why.clone(),
                };
                self.check(&got, cx);
            }
            Msg::Page(WebEvent::Found { any, matches }) => {
                println!("  matches: {matches:?}");
                self.check(&format!("found {any}"), cx);
            }
            Msg::Page(WebEvent::Message { from, text }) => {
                println!("  {from}: {text}");
                self.heard |= text == "it was, 404, rgb(255, 0, 0)";
                self.end(cx);
            }
            Msg::Page(WebEvent::Failed(why)) => {
                eprintln!("{why}");
                std::process::exit(1);
            }
            Msg::Page(WebEvent::Window(url)) => {
                println!("  a window for {url}");
                self.windows.push(url);
            }
            Msg::Page(e) => println!("  {e:?}"),
        }
    }

    fn view(&self, env: &Env) -> El<Msg> {
        let page = Web::served("index.html", file).before("window.before = 'it was'").messages().unseen(400.0, 300.0);
        let page = web(page).key("page").label("Page").size(0.0, 0.0).on_web(Msg::Page);
        col().w_full().h_full().center().fill(env.theme.background).child(text("A page is steered out of sight.")).child(page)
    }

    fn first_window(&self) -> Window {
        Window::new("", "Steer", 500.0, 200.0)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    everglass::run(
        "Steer",
        Steer { orders: orders().into_iter(), answers: answers().into_iter(), heard: false, windows: Vec::new(), done: false },
    )
}
