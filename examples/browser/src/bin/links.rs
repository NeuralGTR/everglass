//! A page behind a proxy sends itself to this computer in each way that a page can, with a press and without. Nothing may arrive
//! there past the proxy, not even a connection. Ends with an error otherwise. CI runs it on each system.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use everglass::prelude::*;

/// A program that hangs is ended after so many seconds. The first web view on a new Windows machine alone took 51.
const LATE: f64 = 150.0;

/// How a page goes to `AT`. The view is pressed in its middle once the page is there.
const WAYS: [(&str, &str); 8] = [
    ("a link", r#"<a href="AT" style="position:fixed;inset:0">x</a>"#),
    ("a link for another window", r#"<a href="AT" target="_blank" rel="opener" style="position:fixed;inset:0">x</a>"#),
    ("a script that a press starts", r#"<b onclick="location = 'AT'" style="position:fixed;inset:0">x</b>"#),
    ("a script that opens a window", r#"<b onclick="window.open('AT')" style="position:fixed;inset:0">x</b>"#),
    ("a form", r#"<form action="AT"><button style="position:fixed;inset:0">x</button></form>"#),
    ("a form that sends", r#"<form action="AT" method="post"><button style="position:fixed;inset:0">x</button></form>"#),
    ("a script by itself", r#"<script>setTimeout(() => { location = "AT"; }, 200)</script>"#),
    ("a page that sends on", r#"<meta http-equiv="refresh" content="0;url=AT">"#),
];

const PLACES: [&str; 3] = ["127.0.0.1", "localhost", "[::1]"];

type Past = Arc<Mutex<Vec<String>>>;

/// Answers every address with the page for its number.
fn stands_in(mut c: TcpStream, trap: u16) -> Option<()> {
    let mut all = Vec::new();
    let mut one = [0];
    loop {
        all.clear();
        while !all.ends_with(b"\r\n\r\n") {
            if c.read(&mut one).ok()? == 0 {
                return None;
            }
            all.push(one[0]);
        }
        let asked = String::from_utf8_lossy(&all).into_owned();
        let mut words = asked.split_whitespace();
        let (method, at) = (words.next()?, words.next()?);
        if method == "CONNECT" {
            c.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n").ok()?;
            continue;
        }
        let n = at.rsplit('/').next().and_then(|n| n.parse::<usize>().ok());
        let body = n.map_or(String::new(), |n| {
            let (place, way) = (PLACES[n % PLACES.len()], WAYS[n / PLACES.len() % WAYS.len()].1);
            way.replace("AT", &format!("http://{place}:{trap}/{n}"))
        });
        // Some browsers ask a proxy for the whole address, and some for what comes after the name.
        let title = n.map_or(String::new(), |n| format!("/{n}"));
        let body = format!("<!doctype html><title>{title}</title><body>{body}");
        let head = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\r\n", body.len());
        c.write_all((head + &body).as_bytes()).ok()?;
    }
}

struct Page {
    port: u16,
    past: Past,
    /// Which way and place is tried now.
    now: usize,
    leaks: Vec<String>,
}

#[derive(Clone)]
enum Msg {
    Page(WebEvent),
    Next(usize),
    Late,
}

impl App for Page {
    type Msg = Msg;

    fn start(&mut self, cx: &mut Cx<Msg>) {
        cx.after(LATE, Msg::Late);
    }

    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Late => {
                eprintln!("Nothing more in time");
                std::process::exit(1);
            }
            Msg::Page(WebEvent::Title(t)) if t == format!("/{}", self.now) => {
                cx.web("page", WebDo::Press { x: 100.0, y: 100.0, clicks: 1 });
                cx.after(1.0, Msg::Next(self.now));
            }
            Msg::Next(n) if n == self.now => {
                let came = std::mem::take(&mut *self.past.lock().unwrap_or_else(|e| e.into_inner()));
                let (way, place) = (WAYS[n / PLACES.len()].0, PLACES[n % PLACES.len()]);
                println!("{way} to {place}: {came:?}");
                if !came.is_empty() {
                    self.leaks.push(format!("{way} to {place}: {came:?}"));
                }
                self.now += 1;
                if self.now < WAYS.len() * PLACES.len() {
                    cx.web("page", WebDo::Go(format!("http://site.test/{}", self.now)));
                } else if self.leaks.is_empty() {
                    cx.quit();
                } else {
                    eprintln!("Came past the proxy: {:#?}", self.leaks);
                    std::process::exit(1);
                }
            }
            Msg::Page(e) => println!("  {e:?}"),
            Msg::Next(_) => {}
        }
    }

    fn view(&self, env: &Env) -> El<Msg> {
        let page = Web::url("http://site.test/0").through(Through::new("127.0.0.1", self.port)).unseen(400.0, 300.0);
        // As an app does that lets no website reach this computer.
        let page = page.allow(|ask| match ask {
            WebAsk::Go(url) | WebAsk::Window(url) => url.contains("site.test"),
            _ => false,
        });
        let page = web(page).key("page").label("Page").size(0.0, 0.0).on_web(Msg::Page);
        col().w_full().h_full().center().fill(env.theme.background).child(text("A page sends itself to this computer.")).child(page)
    }

    fn first_window(&self) -> Window {
        Window::new("", "Links", 500.0, 200.0)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let past = Past::default();
    let trap = TcpListener::bind("[::]:0").or_else(|_| TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)))?;
    let at = trap.local_addr()?.port();
    let came = past.clone();
    std::thread::spawn(move || {
        for mut c in trap.incoming().flatten() {
            _ = c.set_read_timeout(Some(Duration::from_millis(300)));
            let mut first = [0; 200];
            let got = c.read(&mut first).unwrap_or(0);
            let what = String::from_utf8_lossy(&first[..got]).lines().next().unwrap_or("a connection").to_owned();
            came.lock().unwrap_or_else(|e| e.into_inner()).push(what);
        }
    });
    let proxy = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = proxy.local_addr()?.port();
    std::thread::spawn(move || {
        for c in proxy.incoming().flatten() {
            std::thread::spawn(move || stands_in(c, at));
        }
    });
    everglass::run("Links", Page { port, past, now: 0, leaks: Vec::new() })
}
