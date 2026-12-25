//! Lets a page ask for permissions and downloads, and answers later, as an app does that asks its user. Looks at what the page
//! then may do, and at the files. Ends with an error when something is amiss. CI runs it on each system.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use everglass::prelude::*;

/// A program that hangs is ended after so many seconds. It isn't less: the first web view on a new Windows machine alone took 51.
const LATE: f64 = 150.0;

/// The page asks when it is pressed.
const PAGE: &str = r#"<!doctype html><title>Asks</title><body style="margin: 0"><div id="at" style="height: 300px">Press</div><script>
document.getElementById("at").onclick = async () => {
  if (location.pathname == "/notes") window.ipc.postMessage("notes " + await Notification.requestPermission());
  if (location.pathname.startsWith("/place"))
    navigator.geolocation.getCurrentPosition(() => window.ipc.postMessage("place 0"), e => window.ipc.postMessage("place " + e.code));
};
</script>"#;

/// How large the file is that comes in pieces, for about a second and a half.
const SIZE: usize = 1_500_000;

fn byte(i: usize) -> u8 {
    (i % 251) as u8
}

fn answer(mut c: TcpStream) -> Option<()> {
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
    if head.split_whitespace().nth(1)?.starts_with("/file") {
        let file = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"..trial.bin\"\r\n\
             Content-Length: {SIZE}\r\nConnection: close\r\n\r\n"
        );
        c.write_all(file.as_bytes()).ok()?;
        let all: Vec<u8> = (0..SIZE).map(byte).collect();
        for part in all.chunks(SIZE / 15) {
            c.write_all(part).ok()?;
            std::thread::sleep(Duration::from_millis(100));
        }
        return Some(());
    }
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        PAGE.len()
    );
    c.write_all((head + PAGE).as_bytes()).ok()
}

/// What is tried, one after another.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Now {
    /// To a place that is taken, which ends it, and then once more, when it is gone.
    Taken,
    /// Kept where the app says.
    Kept,
    /// Refused while it waits.
    Refused,
    /// Stopped halfway.
    Stopped,
    /// Neither allowed nor waited for.
    Never,
    /// Allowed at once. Only in CI, as it goes into the folder for downloads.
    AtOnce,
    /// Allowed.
    Notes,
    /// Not allowed.
    Place,
    /// The page goes elsewhere before there is an answer.
    Left,
    /// The view goes while a download waits.
    Gone,
}

fn downloads() -> PathBuf {
    std::env::home_dir().unwrap_or_default().join("Downloads")
}

/// Files with the name of the one here, where a web view might put them by itself.
fn strays() -> Vec<PathBuf> {
    let places = [downloads(), std::env::home_dir().unwrap_or_default(), PathBuf::from(".")];
    let all = places.iter().filter_map(|p| std::fs::read_dir(p).ok()).flatten().flatten().map(|f| f.path());
    all.filter(|f| f.file_name().is_some_and(|n| n.to_string_lossy().contains("trial") && n.to_string_lossy().contains(".bin"))).collect()
}

struct Asks {
    port: u16,
    folder: PathBuf,
    now: Now,
    /// How often the app was told how far a download is.
    steps: usize,
    /// How often it was said that the place is taken.
    taken: usize,
    /// What waits.
    waits: Option<u64>,
    /// The page that asks is there.
    there: bool,
    /// It is loaded.
    loaded: bool,
    /// When something was put off, and for how many seconds.
    put_off: Option<(Instant, f64)>,
    /// The view is taken away.
    over: bool,
    /// What looked like a file of this trial before it began.
    before: Vec<PathBuf>,
}

#[derive(Clone)]
enum Msg {
    Page(WebEvent),
    Next(Now),
    End,
    Late,
}

fn wrong(what: impl std::fmt::Display) -> ! {
    eprintln!("{what}");
    std::process::exit(1);
}

impl Asks {
    fn go(&mut self, now: Now, cx: &mut Cx<Msg>) {
        println!("{now:?}");
        (self.now, self.steps, self.waits, self.loaded) = (now, 0, None, false);
        let path = match now {
            Now::Notes => "notes",
            Now::Place => "place",
            Now::Left => "place-again",
            _ => "file",
        };
        cx.web("page", WebDo::Go(format!("http://localhost:{}/{path}", self.port)));
    }

    /// Goes on after a while. A page's event starts that, maybe after a time in which nothing else happened.
    fn later(&mut self, seconds: f64, now: Now, cx: &mut Cx<Msg>) {
        self.put_off = Some((Instant::now(), seconds));
        cx.after(seconds, Msg::Next(now));
    }

    fn file(&self) -> PathBuf {
        self.folder.join(format!("{:?}.bin", self.now))
    }

    fn event(&mut self, e: WebEvent, cx: &mut Cx<Msg>) {
        println!("  {e:?}");
        match (self.now, e) {
            (now, WebEvent::Download { id, name, size, .. }) => {
                if (&*name, size) != ("trial.bin", Some(SIZE as u64)) {
                    wrong(format!("The file is called {name} and has {size:?} bytes"));
                }
                self.waits = Some(id);
                match now {
                    Now::Taken => cx.web("page", WebDo::Save { id, to: self.folder.join("taken.txt") }),
                    Now::Refused => {
                        cx.web("page", WebDo::Drop(id));
                        self.later(1.0, Now::Stopped, cx);
                    }
                    Now::Kept | Now::Stopped => cx.web("page", WebDo::Save { id, to: self.file() }),
                    Now::Gone => cx.after(1.0, Msg::End),
                    _ => wrong("No download was asked for"),
                }
            }
            (Now::Taken, WebEvent::Downloaded { id, worked: false, .. }) if Some(id) == self.waits => {
                self.taken += 1;
                if self.taken == 1 {
                    cx.web("page", WebDo::Save { id, to: self.file() });
                } else {
                    self.later(1.0, Now::Kept, cx);
                }
            }
            (now @ (Now::Kept | Now::Stopped), WebEvent::Downloading { id, got, of }) => {
                self.steps += usize::from(got > 0);
                if Some(id) != self.waits || of != Some(SIZE as u64) || got > SIZE as u64 {
                    wrong("That is another download");
                }
                if now == Now::Stopped && got > 0 {
                    cx.web("page", WebDo::Drop(id));
                }
            }
            (Now::Kept, WebEvent::Downloaded { to, worked: true, .. }) => {
                let whole = std::fs::read(&to).is_ok_and(|b| b.len() == SIZE && b.iter().enumerate().all(|(i, b)| *b == byte(i)));
                if to != self.file() || !whole || self.taken != 2 || self.steps < 2 {
                    wrong(format!("whole: {whole}, taken: {}, steps: {}", self.taken, self.steps));
                }
                self.go(Now::Refused, cx);
            }
            (Now::Stopped, WebEvent::Downloaded { worked: false, .. }) => self.later(1.0, Now::Never, cx),
            // Longer than the file would take.
            (Now::Never, WebEvent::Refused(WebAsk::Download(_))) => self.later(3.0, Now::AtOnce, cx),
            (Now::AtOnce, WebEvent::Downloading { .. }) => {}
            (Now::AtOnce, WebEvent::Downloaded { to, worked: true, .. }) => {
                let whole = std::fs::read(&to).is_ok_and(|b| b.len() == SIZE);
                _ = std::fs::remove_file(&to);
                if !whole || to.parent() != Some(&downloads()) {
                    wrong(format!("It went to {}, whole: {whole}", to.display()));
                }
                self.update(Msg::Next(Now::Notes), cx);
            }
            // Which of the two comes first is not the same everywhere, and an empty page is loaded before.
            (now @ (Now::Notes | Now::Place | Now::Left), e @ (WebEvent::Title(_) | WebEvent::Loaded)) => {
                match e {
                    WebEvent::Title(title) => self.there = title == "Asks",
                    _ => self.loaded = true,
                }
                if self.there && self.loaded {
                    self.loaded = false;
                    println!("Pressed at {now:?}");
                    cx.web("page", WebDo::Press { x: 50.0, y: 50.0, clicks: 1 });
                }
            }
            (now, WebEvent::Asks { id, what, from }) => {
                let wanted = if now == Now::Notes { WebAsk::Notifications } else { WebAsk::Location };
                if what != [wanted] || from != format!("http://localhost:{}", self.port) {
                    wrong(format!("{from} asks for {what:?}"));
                }
                match now {
                    Now::Notes => cx.web("page", WebDo::Answer { id, yes: true }),
                    Now::Place => cx.web("page", WebDo::Answer { id, yes: false }),
                    _ => {
                        // The answer comes too late, which must do nothing.
                        self.go(Now::Gone, cx);
                        cx.web("page", WebDo::Answer { id, yes: true });
                    }
                }
            }
            (Now::Notes, WebEvent::Message { text, .. }) if text == "notes granted" => self.go(Now::Place, cx),
            (Now::Place, WebEvent::Message { text, .. }) if text == "place 1" => self.go(Now::Left, cx),
            (_, WebEvent::Failed(why)) => wrong(why),
            (_, WebEvent::Refused(ask)) => wrong(format!("Refused: {ask:?}")),
            (_, WebEvent::Message { text, .. }) => wrong(format!("The page got: {text}")),
            (_, WebEvent::Downloaded { .. }) => wrong("It ended in another way"),
            _ => {}
        }
    }
}

impl App for Asks {
    type Msg = Msg;

    fn start(&mut self, cx: &mut Cx<Msg>) {
        cx.after(LATE, Msg::Late);
        self.go(Now::Taken, cx);
    }

    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        if let (Msg::Next(_), Some((since, seconds))) = (&m, self.put_off.take()) {
            let real = since.elapsed().as_secs_f64();
            if real < seconds - 0.05 {
                wrong(format!("What should come after {seconds} seconds came after {real:.2}"));
            }
        }
        match m {
            Msg::Late => wrong(format!("Nothing more in time, at {:?}", self.now)),
            Msg::Page(e) => self.event(e, cx),
            Msg::Next(Now::AtOnce) if std::env::var_os("CI").is_none() => self.update(Msg::Next(Now::Notes), cx),
            // macOS has no notifications for pages, and asks nobody where the user is.
            Msg::Next(Now::Notes) if cfg!(target_os = "macos") => self.go(Now::Gone, cx),
            Msg::Next(now) => self.go(now, cx),
            Msg::End if !self.over => {
                self.over = true;
                cx.after(1.0, Msg::End);
            }
            Msg::End => {
                let mut left: Vec<_> = std::fs::read_dir(&self.folder).into_iter().flatten().flatten().map(|f| f.file_name()).collect();
                left.sort();
                println!("There is: {left:?}");
                if left != ["Kept.bin", "taken.txt"] {
                    wrong("Something is left of a download that was stopped");
                }
                let others: Vec<_> = strays().into_iter().filter(|f| !self.before.contains(f)).collect();
                if !others.is_empty() {
                    wrong(format!("There are files that nobody allowed: {others:?}"));
                }
                cx.quit();
            }
        }
    }

    fn view(&self, env: &Env) -> El<Msg> {
        let now = self.now;
        let page = Web::html("")
            .messages()
            .unseen(400.0, 300.0)
            .allow(move |ask| matches!(ask, WebAsk::Go(_)) || now == Now::AtOnce)
            .later(move |_| now != Now::Never);
        // Linux doesn't ask about notifications for a page that keeps nothing.
        let kept = matches!(now, Now::Notes | Now::Place | Now::Left);
        let page = if kept { page.profile_in(std::env::temp_dir().join("everglass-asks-profile")) } else { page };
        let page = web(page).key("page").label("Page").size(0.0, 0.0).on_web(Msg::Page);
        // In the end it goes while a download waits.
        let page = (!self.over).then_some(page);
        col().w_full().h_full().center().fill(env.theme.background).child(text("A page asks for things.")).maybe(page)
    }

    fn first_window(&self) -> Window {
        Window::new("", "Asks", 500.0, 200.0)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let server = TcpListener::bind("127.0.0.1:0")?;
    let port = server.local_addr()?.port();
    std::thread::spawn(move || {
        for c in server.incoming().flatten() {
            std::thread::spawn(move || answer(c));
        }
    });
    let folder = std::env::temp_dir().join(format!("everglass-asks-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    std::fs::write(folder.join("taken.txt"), "mine")?;
    let app = Asks {
        port,
        folder: folder.clone(),
        now: Now::Taken,
        steps: 0,
        taken: 0,
        waits: None,
        there: false,
        loaded: false,
        put_off: None,
        over: false,
        before: strays(),
    };
    let done = everglass::run("Asks", app);
    _ = std::fs::remove_dir_all(&folder);
    done
}
