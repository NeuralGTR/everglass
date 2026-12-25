//! Gives a profile browser extensions, turns them off, on again and takes them away, and looks each time at what they do to a
//! page. Where a system has none, the app has to be told, and the page has to come all the same. Ends with an error
//! otherwise. CI runs it on each system.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use everglass::prelude::*;

/// A program that hangs is ended after so many seconds. It isn't less: the first web view on a new Windows machine alone took 51.
const LATE: f64 = 150.0;

/// Each path that was asked for.
type Asked = Arc<Mutex<Vec<String>>>;

/// It says after a while what was done to it. On macOS 26 a background that is still being started may leave the first
/// message without an answer, so the extension says it again.
const PAGE: &str = "<title>Alone</title><script>
setTimeout(() => window.ipc.postMessage(location.pathname + '|' + (document.documentElement.dataset.touched ?? 'nobody')), 4000);
setTimeout(() => window.ipc.postMessage('said:' + document.documentElement.dataset.said), 3900);
</script>";

fn answer(mut c: TcpStream, asked: &Asked) -> Option<()> {
    c.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut one = [0];
        if c.read(&mut one).ok()? == 0 {
            return None;
        }
        head.push(one[0]);
    }
    let path = String::from_utf8(head).ok()?.split_whitespace().nth(1)?.to_owned();
    asked.lock().unwrap_or_else(|e| e.into_inner()).push(path);
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        PAGE.len()
    );
    c.write_all((head + PAGE).as_bytes()).ok()
}

/// An extension that marks each page, answers what a page of it says, and asks for something from its own background.
fn write(folder: &Path, port: u16) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let manifest = r#"{"manifest_version": 3, "name": "Marker", "version": "1.0", "description": "Marks pages.",
"host_permissions": ["http://127.0.0.1/*"], "background": {"service_worker": "back.js"},
"content_scripts": [{"matches": ["http://127.0.0.1/*"], "js": ["mark.js"], "run_at": "document_start"}]}"#;
    std::fs::write(folder.join("manifest.json"), manifest)?;
    let mark = "const page = document.documentElement.dataset;
page.touched = 'marked';
const say = left => (globalThis.browser ?? chrome).runtime.sendMessage('hello').then(a => {
  page.said = (page.said ?? '') + ' ' + a;
  if (a || !left) page.touched += ', ' + a; else setTimeout(say, 200, left - 1);
}, e => page.touched += ', ' + e);
say(10);";
    std::fs::write(folder.join("mark.js"), mark)?;
    let back = "(globalThis.browser ?? chrome).runtime.onMessage.addListener((what, from, answer) => { answer('heard ' + what); });";
    std::fs::write(folder.join("back.js"), format!("{back}\nfetch('http://127.0.0.1:{port}/background').catch(() => {{}});"))
}

struct Extended {
    port: u16,
    asked: Asked,
    folder: PathBuf,
    /// Which part of the trial it is.
    at: usize,
}

#[derive(Clone)]
enum Msg {
    Page(WebEvent),
    Late,
}

fn wrong(what: impl std::fmt::Display) -> ! {
    eprintln!("{what}");
    std::process::exit(1);
}

impl Extended {
    fn extensions(&self) -> Vec<Extension> {
        let own = Extension::new(self.folder.join("marker"));
        match self.at {
            0 => vec![own, Extension::new(self.folder.join("nothing"))],
            1 => vec![own.off()],
            2 => vec![own],
            _ => Vec::new(),
        }
    }
}

impl App for Extended {
    type Msg = Msg;

    fn start(&mut self, cx: &mut Cx<Msg>) {
        cx.after(LATE, Msg::Late);
    }

    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        let e = match m {
            Msg::Late => wrong("It isn't done in time."),
            Msg::Page(e) => e,
        };
        match e {
            WebEvent::Extensions(became) => {
                println!("{}: {became:?}", self.at);
                let own = became.first().is_none_or(|b| if cfg!(target_os = "linux") { b.is_err() } else { b.as_deref() == Ok("Marker") });
                if became.len() != self.extensions().len() || !own || became.get(1).is_some_and(Result::is_ok) {
                    wrong("That isn't what should have become of them.");
                }
                if self.at > 0 {
                    cx.web("page", WebDo::Go(format!("http://127.0.0.1:{}/{}", self.port, self.at)));
                }
            }
            WebEvent::Message { text, .. } => {
                println!("{text}");
                if text.starts_with("said:") {
                    return;
                }
                let there = self.at.is_multiple_of(2) && self.at < 3 && !cfg!(target_os = "linux");
                if text != format!("/{}|{}", self.at, if there { "marked, heard hello" } else { "nobody" }) {
                    wrong("The page should have been marked only by an extension that runs.");
                }
                if self.at < 3 {
                    self.at += 1;
                    return;
                }
                let asked = self.asked.lock().unwrap_or_else(|e| e.into_inner());
                println!("Asked for: {asked:?}");
                if asked.iter().any(|a| a == "/background") == cfg!(target_os = "linux") {
                    wrong("The background of the extension should have run where there are extensions.");
                }
                println!("Extensions do what the app says.");
                cx.quit();
            }
            WebEvent::Failed(why) => wrong(why),
            WebEvent::Unreachable { url, why } => wrong(format!("{url}: {why:?}")),
            _ => {}
        }
    }

    fn view(&self, env: &Env) -> El<Msg> {
        let page = Web::url(format!("http://127.0.0.1:{}/0", self.port)).profile("extended").messages();
        let page = page.extensions(self.extensions()).allow(|ask| matches!(ask, WebAsk::Go(_)));
        stack().fill(env.theme.background).p(20.0).child(web(page).key("page").label("Page").size(300.0, 200.0).on_web(Msg::Page))
    }

    fn prefers_x11(&self) -> bool {
        true
    }

    fn first_window(&self) -> Window {
        Window::new("", "Extended", 340.0, 260.0)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let server = TcpListener::bind("127.0.0.1:0")?;
    let (port, asked) = (server.local_addr()?.port(), Asked::default());
    let all = asked.clone();
    std::thread::spawn(move || {
        for c in server.incoming().flatten() {
            let asked = all.clone();
            std::thread::spawn(move || answer(c, &asked));
        }
    });
    let folder = std::env::temp_dir().join(format!("everglass-extended-{}", std::process::id()));
    write(&folder.join("marker"), port)?;
    let done = everglass::run("Extended", Extended { port, asked, folder: folder.clone(), at: 0 });
    _ = std::fs::remove_dir_all(&folder);
    done
}
