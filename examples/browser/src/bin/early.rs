//! Trial: which presses does a page hear right after it has loaded?
use std::io::{Read, Write};
use std::time::Instant;

use everglass::prelude::*;

const SCRIPT: &str = "<script>onkeydown = e => document.documentElement.dataset.heard = (document.documentElement.dataset.heard ?? '') + ' ' + e.key+'@'+Math.round(performance.now()); onpointerdown = e => document.documentElement.dataset.heard = (document.documentElement.dataset.heard ?? '') + ' ' + Math.round((e.clientX-10)/4)+'@'+Math.round(performance.now())</script>";

struct Early {
    page: String,
    how: String,
    port: u16,
    loaded: Option<Instant>,
    begun: bool,
    many: u32,
}

#[derive(Clone)]
enum Msg {
    Page(WebEvent),
    Press,
    Ask,
    Late,
}

impl App for Early {
    type Msg = Msg;

    fn start(&mut self, cx: &mut Cx<Msg>) {
        cx.after(45.0, Msg::Late);
    }

    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Page(WebEvent::Loaded) if self.loaded.is_none() => {
                self.loaded = Some(Instant::now());
                if self.how != "frames" {
                    cx.after(0.0, Msg::Press);
                } else {
                    let script = "const t = performance.now(); await new Promise(r => { requestAnimationFrame(() => requestAnimationFrame(r)); setTimeout(r, 3000) }); return Math.round(performance.now() - t)";
                    cx.web("page", WebDo::Run { id: 1, script: script.into() });
                }
            }
            Msg::Page(WebEvent::Ran { id: 1, answer }) => {
                println!("  waited {answer:?}, {} ms after it had loaded", self.loaded.map_or(0, |l| l.elapsed().as_millis()));
                cx.after(0.0, Msg::Press);
            }
            Msg::Press => {
                if !self.begun {
                    self.begun = true;
                    cx.after(if self.how == "now" { 4.5 } else { 2.5 }, Msg::Ask);
                }
                if self.how == "key" {
                    cx.web("page", WebDo::Key(Key::Enter));
                    return;
                }
                cx.web("page", WebDo::Press { x: 10.0 + f64::from(self.many) * 4.0, y: 100.0, clicks: 1 });
                if self.how == "press" {
                    cx.web("page", WebDo::Key(Key::Enter));
                    return;
                }
                self.many += 1;
                if self.many < 75 {
                    cx.after(0.04, Msg::Press);
                }
            }
            Msg::Ask => {
                let script = "const heard = (document.documentElement.dataset.heard ?? '').split(' ').slice(1); return heard.slice(0, 6).join(' ') + ' of ' + heard.length + ', paint ' + performance.getEntriesByType('paint').map(p => p.name + ' ' + Math.round(p.startTime)).join(', ') + ', load ' + Math.round(performance.getEntriesByType('navigation')[0]?.loadEventEnd ?? 0)";
                cx.web("page", WebDo::Run { id: 2, script: script.into() });
            }
            Msg::Page(WebEvent::Ran { answer, .. }) => {
                println!("PRESS {} {}: {answer:?}", self.how, self.page);
                cx.quit();
            }
            Msg::Page(WebEvent::Failed(why)) => println!("  failed: {why}"),
            Msg::Late => {
                println!("PRESS {} {}: late", self.how, self.page);
                cx.quit();
            }
            Msg::Page(_) => {}
        }
    }

    fn view(&self, _: &Env) -> El<Msg> {
        let page = if self.page == "html" { Web::html(body("text")) } else { Web::url(format!("http://127.0.0.1:{}/{}", self.port, self.page)) };
        let page = page.unseen(400.0, 300.0).allow(|ask| matches!(ask, WebAsk::Go(_)));
        col().child(web(page).key("page").label("Page").size(0.0, 0.0).on_web(Msg::Page))
    }

    fn first_window(&self) -> Window {
        Window::new("", "Early", 500.0, 200.0)
    }
}

fn body(page: &str) -> String {
    let more = match page {
        "text" => "Words",
        "late" => "<script>setTimeout(() => document.body.append('Words'), 1000)</script>",
        _ => "",
    };
    format!("<!doctype html><title>x</title><body style='height: 280px'>{SCRIPT}{more}")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let door = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = door.local_addr()?.port();
    std::thread::spawn(move || {
        for mut c in door.incoming().flatten() {
            std::thread::spawn(move || {
                let mut b = [0; 4096];
                let n = c.read(&mut b).unwrap_or(0);
                let asked = String::from_utf8_lossy(&b[..n]).into_owned();
                let page = body(asked.split_whitespace().nth(1).unwrap_or("/").trim_start_matches('/'));
                _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{page}", page.len()).as_bytes());
            });
        }
    });
    everglass::run("Early", Early { how: words[0].clone(), page: words[1].clone(), port, loaded: None, begun: false, many: 0 })
}
