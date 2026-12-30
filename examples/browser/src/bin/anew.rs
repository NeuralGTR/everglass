//! Opens a page of a kept profile through a proxy, then through another one, and is ended the hard way. Then it starts anew
//! with two others, several times. Each page has to come, and each proxy has to be asked for its own page only. On Windows a
//! profile's browser keeps its proxy until it has ended, and elsewhere a closed page could still ask for something through the
//! new one, so there a view has to wait. In every second round the first page also opens a window that closes itself. At last two views of one profile want two proxies at once on Windows, which never works
//! and has to be said. Ends with an error otherwise. CI runs it on each system.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use everglass::prelude::*;

/// A program that hangs is ended after so many seconds. It isn't less: the first web view on a new Windows machine alone took 51.
const LATE: f64 = 40.0;

/// How often it is ended and started anew.
const ROUNDS: usize = 6;

/// The paths that each proxy was asked for.
type Asked = Arc<Mutex<Vec<String>>>;

/// The lines before the body of what is asked, or nothing when it ends before.
fn head(from: &mut TcpStream) -> Option<String> {
    let mut all = Vec::new();
    let mut one = [0];
    while !all.ends_with(b"\r\n\r\n") {
        if all.len() > 65_536 || from.read(&mut one).ok()? == 0 {
            return None;
        }
        all.push(one[0]);
    }
    String::from_utf8(all).ok()
}

/// Is a proxy and the one website behind it, whose page goes on asking.
fn stands_in(mut c: TcpStream, asked: &Asked) -> Option<()> {
    let mut first = head(&mut c)?;
    let mut at = first.split_whitespace().nth(1)?.to_owned();
    if first.starts_with("CONNECT ") {
        c.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n").ok()?;
        first = head(&mut c)?;
        at = format!("http://{at}{}", first.split_whitespace().nth(1)?);
    }
    // The browser asks for things of its own, too.
    let path = at.strip_prefix("http://site.test")?.trim_start_matches(":80").to_owned();
    let page = path.trim_start_matches("/page-").trim_end_matches("/still").trim_end_matches("/window").to_owned();
    let window = path.ends_with("/window");
    asked.lock().unwrap_or_else(|e| e.into_inner()).push(path);
    let more = if window { "setTimeout(close, 300)".into() } else { format!("onclick = () => open('/page-{page}/window')") };
    let body = format!(
        "<title>Page {page}</title><body style='height: 100vh'><script>setInterval(() => fetch('/page-{page}/still'), 10); {more}</script>"
    );
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nCache-Control: no-store\r\nConnection: close\r\n";
    c.write_all(format!("{head}Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).ok()
}

/// Opens a proxy and gives its port.
fn open(asked: &Asked) -> std::io::Result<u16> {
    let proxy = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = proxy.local_addr()?.port();
    let asked = asked.clone();
    std::thread::spawn(move || {
        for c in proxy.incoming().flatten() {
            let asked = asked.clone();
            std::thread::spawn(move || stands_in(c, &asked));
        }
    });
    Ok(port)
}

/// Shows the page of the first proxy, and then that of the second.
struct Anew {
    /// The number of the first page. The second has the next.
    first: usize,
    ports: [u16; 2],
    /// The first page stays, so that the second can't come.
    both: bool,
    /// The first page opens a window, which closes itself before the second page comes.
    opens: bool,
    window: Option<u64>,
    second: Option<Instant>,
}

#[derive(Clone)]
enum Msg {
    Page(usize, WebEvent),
    Window(WebEvent),
    Late,
    Again,
}

fn wrong(what: impl std::fmt::Display) -> ! {
    eprintln!("{what}");
    std::process::exit(1);
}

impl App for Anew {
    type Msg = Msg;

    fn start(&mut self, cx: &mut Cx<Msg>) {
        cx.after(LATE, Msg::Late);
        cx.after(15.0, Msg::Again);
        cx.after(25.0, Msg::Again);
    }

    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match &m {
            Msg::Page(w, e) => eprintln!("    page {w}: {e:?}"),
            Msg::Window(e) => eprintln!("    window: {e:?}"),
            _ => {}
        }
        match m {
            Msg::Again if self.opens && self.window.is_none() => {
                eprintln!("    pressing again");
                cx.web("page", WebDo::Press { x: 30.0, y: 30.0, clicks: 1 });
            }
            Msg::Again => {}
            Msg::Late => wrong("It isn't done in time."),
            Msg::Page(which, WebEvent::Title(t)) if t == format!("Page {}", self.first + which) => match (which, self.second) {
                (0, None) if self.opens => {}
                (0, None) => self.second = Some(Instant::now()),
                (1, Some(_)) if self.both => wrong("A profile went through two proxies at once."),
                (1, Some(since)) => {
                    eprintln!("  the second page came after {} ms", since.elapsed().as_millis());
                    println!("There");
                }
                _ => {}
            },
            Msg::Page(0, WebEvent::Loaded) if self.opens && self.window.is_none() => {
                cx.web("page", WebDo::Press { x: 30.0, y: 30.0, clicks: 1 });
            }
            Msg::Page(0, WebEvent::Window { id, .. }) => self.window = Some(id),
            Msg::Window(WebEvent::Closed) => self.second = Some(Instant::now()),
            Msg::Window(WebEvent::Failed(why)) => wrong(format!("The window: {why}")),
            Msg::Page(1, WebEvent::Failed(why)) if self.both => {
                let waited = self.second.map_or(0, |s| s.elapsed().as_secs());
                eprintln!("  after {waited} s: {why}");
                if !why.contains("0x8007139F") || !(9..60).contains(&waited) {
                    wrong("This is something else.");
                }
                println!("There");
            }
            Msg::Page(which, WebEvent::Failed(why)) => wrong(format!("Page {}: {why}", self.first + which)),
            Msg::Page(which, WebEvent::Unreachable { why, .. }) => wrong(format!("Page {}: {why:?}", self.first + which)),
            Msg::Page(..) | Msg::Window(_) => {}
        }
    }

    fn view(&self, env: &Env) -> El<Msg> {
        let page = |which: usize, key: &str| {
            let page = Web::url(format!("http://site.test/page-{}", self.first + which))
                .through(Through::new("127.0.0.1", self.ports[which]))
                .profile("anew")
                .unseen(400.0, 300.0)
                .allow(|ask| matches!(ask, WebAsk::Go(_) | WebAsk::Window(_)));
            web(page).key(key).label("Page").size(0.0, 0.0).on_web(move |e| Msg::Page(which, e))
        };
        let all = col().w_full().h_full().center().fill(env.theme.background).child(text("A page gets another proxy."));
        match (self.second, self.both) {
            (None, _) => {
                let window = |id| Web::opened(id).unseen(400.0, 300.0).allow(|ask| matches!(ask, WebAsk::Go(_)));
                let window = |id| web(window(id)).key("window").label("Window").size(0.0, 0.0).on_web(Msg::Window);
                all.child(page(0, "page")).children(self.window.map(window))
            }
            (Some(_), false) => all.child(page(1, "page")),
            (Some(_), true) => all.child(page(0, "page")).child(page(1, "other")),
        }
    }

    fn first_window(&self) -> Window {
        Window::new("", "Anew", 500.0, 200.0)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    if let [how, first, one, two] = &words[..] {
        let app = Anew {
            first: first.parse()?,
            ports: [one.parse()?, two.parse()?],
            both: how == "both",
            opens: how == "window",
            window: None,
            second: None,
        };
        return everglass::run("Anew", app);
    }
    let all: Vec<Asked> = (0..ROUNDS * 2 + 2).map(|_| Asked::default()).collect();
    let ports = all.iter().map(open).collect::<Result<Vec<_>, _>>()?;
    let run = |how: &str, first: usize| -> Result<(), Box<dyn std::error::Error>> {
        let since = Instant::now();
        let words = [how.to_owned(), first.to_string(), ports[first].to_string(), ports[first + 1].to_string()];
        let mut app = Command::new(std::env::current_exe()?).args(words).stdout(Stdio::piped()).spawn()?;
        let mut said = String::new();
        BufReader::new(app.stdout.take().ok_or("It says nothing")?).read_line(&mut said)?;
        // Not asked to end: it has no time to close its pages.
        app.kill()?;
        app.wait()?;
        println!("{how} {first}: {:?} after {} ms", said.trim(), since.elapsed().as_millis());
        if said.trim() == "There" { Ok(()) } else { Err("A page didn't come".into()) }
    };
    for round in 0..ROUNDS {
        run(if round % 2 == 0 { "change" } else { "window" }, round * 2)?;
    }
    let last = ROUNDS * 2;
    if cfg!(windows) {
        run("both", last)?;
    }
    // What was closed or ended would still ask by now.
    std::thread::sleep(Duration::from_secs(1));
    for (n, asked) in all.iter().enumerate() {
        let asked = asked.lock().unwrap_or_else(|e| e.into_inner());
        let own = asked.iter().filter(|a| **a == format!("/page-{n}") || **a == format!("/page-{n}/still")).count();
        println!("Proxy {n} was asked {own} times for its own page.");
        if let Some(other) =
            asked.iter().find(|a| a.starts_with("/page-") && !a.starts_with(&format!("/page-{n}/")) && **a != format!("/page-{n}"))
        {
            return Err(format!("Proxy {n} was asked for {other}").into());
        }
        // The last two are only there on Windows, and the second of them must not be used.
        let used = n < last || (cfg!(windows) && n == last);
        if (own > 0) != used {
            return Err(format!("Proxy {n} was asked {own} times").into());
        }
    }
    println!("Each page came through its own proxy.");
    Ok(())
}
