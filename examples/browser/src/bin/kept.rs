//! Puts cookies into a profile that is kept, looks at what a website then gets and what its scripts see, and clears the
//! profile again. Ends with an error when something is amiss. CI runs it on each system.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use everglass::prelude::*;

/// A program that hangs is ended after so many seconds. It isn't less: the first web view on a new Windows machine alone took 51.
const LATE: f64 = 150.0;

/// Each path that was asked for, with its cookies.
type Asked = Arc<Mutex<Vec<(String, String)>>>;

/// The page keeps something too, and says what it sees.
const PAGE: &str = "<title>Kept</title><script>
const kept = localStorage.getItem('kept') ?? 'nothing';
localStorage.setItem('kept', 'something');
window.ipc.postMessage(`${location.pathname}|${document.cookie}|${kept}`);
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
    let head = String::from_utf8(head).ok()?;
    let path = head.split_whitespace().nth(1)?.to_owned();
    let cookies = head.lines().filter_map(|l| l.split_once(": ")).find(|(k, _)| k.eq_ignore_ascii_case("cookie"));
    asked.lock().unwrap_or_else(|e| e.into_inner()).push((path, cookies.map(|(_, v)| v.to_owned()).unwrap_or_default()));
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        PAGE.len()
    );
    c.write_all((head + PAGE).as_bytes()).ok()
}

struct Kept {
    port: u16,
    asked: Asked,
    /// Another view with the same profile is there.
    both: bool,
    /// Where the profile is.
    folder: std::path::PathBuf,
    /// What was said of the profile, and of one that can't be kept.
    said: [Option<bool>; 2],
}

#[derive(Clone)]
enum Msg {
    Page(WebEvent),
    /// From a view whose profile can't be kept.
    Lost(WebEvent),
    Late,
}

fn wrong(what: impl std::fmt::Display) -> ! {
    eprintln!("{what}");
    std::process::exit(1);
}

impl Kept {
    fn go(&self, path: &str) -> WebDo {
        WebDo::Go(format!("http://127.0.0.1:{}{path}", self.port))
    }

    fn cookies(&self) -> Vec<Cookie> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let cookie = |name: &str, value: &str| Cookie { secure: false, until: Some(now + 3600), ..Cookie::new("127.0.0.1", name, value) };
        vec![
            cookie("seen", "one"),
            Cookie { hidden: true, across: Some(Across::Links), ..cookie("hidden", "two") },
            cookie("wrong", "three; Domain=example.com"),
            Cookie { until: Some(now - 3600), ..cookie("over", "four") },
            Cookie { path: "/deep".into(), ..cookie("deep", "five") },
            Cookie { until: None, ..cookie("short", "six") },
            Cookie { site: "elsewhere.example".into(), ..cookie("other", "seven") },
        ]
    }

    /// What the server got with this path has to be these cookies.
    fn check(&self, path: &str, seen: &str, wanted: &[&str], in_page: &[&str]) {
        let asked = self.asked.lock().unwrap_or_else(|e| e.into_inner());
        let got = asked.iter().rev().find(|a| a.0 == path).map(|a| a.1.clone()).unwrap_or_default();
        let sorted = |s: &str| {
            let mut all: Vec<String> = s.split("; ").filter(|c| !c.is_empty()).map(str::to_owned).collect();
            all.sort();
            all
        };
        println!("{path}: the website got {got:?}, the page sees {seen:?}");
        if sorted(&got) != wanted || sorted(seen) != in_page {
            wrong(format!("It should have been {wanted:?} and {in_page:?}."));
        }
    }
}

impl App for Kept {
    type Msg = Msg;

    fn start(&mut self, cx: &mut Cx<Msg>) {
        cx.after(LATE, Msg::Late);
        cx.web("page", WebDo::Clear(1));
        // All in one go: each has to wait for the one before.
        cx.web("page", WebDo::Cookies { id: 2, cookies: self.cookies() });
        cx.web("page", self.go("/first"));
    }

    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        let e = match m {
            Msg::Late => wrong("It isn't done in time."),
            Msg::Page(WebEvent::Kept(how)) => {
                println!("Kept: {how:?}");
                // macOS doesn't say where.
                let there = if cfg!(target_os = "macos") { how == Ok(None) } else { how == Ok(Some(self.folder.join("web"))) };
                self.said[0] = Some(there);
                return;
            }
            Msg::Page(e) => e,
            Msg::Lost(e) => {
                if let WebEvent::Kept(how) = e {
                    println!("The other: {how:?}");
                    self.said[1] = Some(how.is_err());
                }
                return;
            }
        };
        match e {
            WebEvent::Cookies { id, refused } => {
                println!("Cookies {id}: refused {refused:?}");
                if (id, &refused[..]) != (2, &[2]) {
                    wrong("Only the third cookie is wrong.");
                }
            }
            WebEvent::Cleared { id, done } => {
                println!("Cleared {id}: {done:?}");
                if let Err(why) = done {
                    wrong(why);
                }
                if id == 3 {
                    cx.web("page", self.go("/last"));
                }
            }
            WebEvent::Message { text, .. } => {
                let mut parts = text.split('|');
                let (Some(path), Some(seen), Some(kept)) = (parts.next(), parts.next(), parts.next()) else { wrong(text) };
                match path {
                    "/first" => {
                        self.check(path, seen, &["hidden=two", "seen=one", "short=six"], &["seen=one", "short=six"]);
                        if kept != "nothing" {
                            wrong("The profile wasn't cleared at the beginning.");
                        }
                        cx.web("page", self.go("/deep/down"));
                    }
                    "/deep/down" => {
                        self.check(
                            path,
                            seen,
                            &["deep=five", "hidden=two", "seen=one", "short=six"],
                            &["deep=five", "seen=one", "short=six"],
                        );
                        self.both = true;
                    }
                    "/other" => {
                        self.check(path, seen, &["hidden=two", "seen=one", "short=six"], &["seen=one", "short=six"]);
                        if kept != "something" {
                            wrong("The other view doesn't have the same storage.");
                        }
                        self.both = false;
                        cx.web("page", WebDo::Clear(3));
                    }
                    "/last" => {
                        self.check(path, seen, &[], &[]);
                        if kept != "nothing" {
                            wrong("The storage is still there.");
                        }
                        if self.said != [Some(true); 2] {
                            wrong(format!("Of the profiles was said: {:?}", self.said));
                        }
                        println!("The profile keeps and forgets.");
                        cx.quit();
                    }
                    _ => wrong(path),
                }
            }
            WebEvent::Failed(why) => wrong(why),
            WebEvent::Unreachable { url, why } => wrong(format!("{url}: {why:?}")),
            _ => {}
        }
    }

    fn view(&self, env: &Env) -> El<Msg> {
        let one = |first: Web, key: &str| {
            let first = first.profile_in(&self.folder).messages().allow(|ask| matches!(ask, WebAsk::Go(_)));
            web(first).key(key).label("Page").size(300.0, 200.0).on_web(Msg::Page)
        };
        let other = self.both.then(|| one(Web::url(format!("http://127.0.0.1:{}/other", self.port)), "other"));
        let lost = web(Web::html("").profile_in("no/whole/path")).key("lost").label("Lost").size(0.0, 0.0).on_web(Msg::Lost);
        let first = one(Web::html("<title>Empty</title>"), "page");
        row().fill(env.theme.background).p(20.0).gap(20.0).child(first).child(lost).maybe(other)
    }

    fn prefers_x11(&self) -> bool {
        true
    }

    fn first_window(&self) -> Window {
        Window::new("", "Kept", 680.0, 260.0)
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
    everglass::run("Kept", Kept { port, asked, both: false, folder: std::env::temp_dir().join("everglass-kept"), said: [None; 2] })
}
