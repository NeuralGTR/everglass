//! Opens a page with frames in it, and goes where nothing can be reached. The app has to be asked about the page and about
//! its frames apart, and to be told why each address can't be reached. At last it goes to a page that never ends loading, which has
//! to be said to be there all the same. Ends with an error otherwise. CI runs it on each
//! system. It needs `openssl`, for a server whose certificate is worth nothing.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use everglass::prelude::*;

/// A program that hangs is ended after so many seconds. It isn't less: the first web view on a new Windows machine alone took 51.
const LATE: f64 = 150.0;

/// What was asked of the server.
type Asked = Arc<Mutex<Vec<String>>>;

const TOP: &str = r#"<title>Top</title><iframe src="/frame"></iframe><iframe src="/page-only"></iframe><iframe src="/neither"></iframe>"#;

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
    if path == "/never" {
        std::thread::sleep(Duration::from_secs(30));
        return None;
    }
    // Whatever is shown says so.
    let shown = format!("<script>fetch('/shown{path}')</script>");
    let body = match path.as_str() {
        "/" => TOP.to_owned(),
        "/hangs" => r#"<title>Hangs</title><img src="/never">"#.to_owned(),
        "/frame" => format!(r#"{shown}<iframe src="/inner"></iframe><iframe src="/inner-no"></iframe>"#),
        _ => shown,
    };
    asked.lock().unwrap_or_else(|e| e.into_inner()).push(path);
    let head = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    c.write_all((head + &body).as_bytes()).ok()
}

/// A server that can't show who it is. It ends with this.
struct Stranger(Child, u16);

impl Drop for Stranger {
    fn drop(&mut self) {
        _ = self.0.kill();
    }
}

fn stranger() -> Result<Stranger, Box<dyn std::error::Error>> {
    let port = free()?;
    let folder = std::env::temp_dir().join(format!("everglass-reach-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let (key, sign) = (folder.join("key.pem"), folder.join("sign.pem"));
    let made = Command::new("openssl")
        .args(["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-subj", "/CN=localhost"])
        .arg("-keyout")
        .arg(&key)
        .arg("-out")
        .arg(&sign)
        .stderr(Stdio::null())
        .status()?;
    if !made.success() {
        return Err("openssl made no certificate".into());
    }
    let mut run = Command::new("openssl");
    run.args(["s_server", "-www", "-accept", &port.to_string(), "-key"]).arg(&key).arg("-cert").arg(&sign);
    let child = run.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    let server = Stranger(child, port);
    let there = (0..100).any(|_| {
        std::thread::sleep(Duration::from_millis(50));
        TcpStream::connect(("127.0.0.1", port)).is_ok()
    });
    _ = std::fs::remove_dir_all(&folder);
    if there { Ok(server) } else { Err("openssl opened no server".into()) }
}

/// A port where nobody listens.
fn free() -> std::io::Result<u16> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

struct Reach {
    home: String,
    asked: Asked,
    /// Where it goes, one after another, and what has to be said of it.
    ways: Vec<(String, Option<Unreached>)>,
    at: usize,
    refused: Vec<WebAsk>,
    /// The first page is there.
    there: bool,
    /// The page went away from the first one.
    left: bool,
    /// Whose page it is that is seen.
    seen: String,
}

#[derive(Clone)]
enum Msg {
    Page(WebEvent),
    Frames,
    Leave,
    Hung,
    Late,
}

fn end(why: &str) -> ! {
    eprintln!("{why}");
    std::process::exit(1);
}

impl Reach {
    fn go(&self, cx: &mut Cx<Msg>) {
        match self.ways.get(self.at) {
            Some((url, _)) => {
                println!("To {url}");
                cx.web("page", WebDo::Go(url.clone()));
            }
            None => cx.web("page", WebDo::Go(self.hangs())),
        }
    }

    fn hangs(&self) -> String {
        format!("{}hangs", self.home)
    }

    /// The frames that may be there are, at any depth, and no other.
    fn frames(&self) -> Result<(), String> {
        let asked = self.asked.lock().unwrap_or_else(|e| e.into_inner());
        println!("Asked for: {asked:?}\nRefused: {:?}", self.refused);
        let mut shown: Vec<&str> = asked.iter().filter_map(|a| a.strip_prefix("/shown")).collect();
        shown.sort_unstable();
        if shown != ["/frame", "/inner"] {
            return Err(format!("These frames are shown: {shown:?}"));
        }
        let home = self.home.trim_end_matches('/');
        // Linux doesn't say of one that may go nowhere whether it is a frame.
        let refused = |path: &str, sure: bool| {
            let url = format!("{home}{path}");
            self.refused.contains(&WebAsk::Frame(url.clone())) || !sure && self.refused.contains(&WebAsk::Go(url))
        };
        let sure = !cfg!(target_os = "linux");
        if !refused("/page-only", true) || !refused("/neither", sure) || !refused("/inner-no", sure) {
            return Err("The app wasn't told of a frame that was refused".into());
        }
        Ok(())
    }
}

impl App for Reach {
    type Msg = Msg;

    fn start(&mut self, cx: &mut Cx<Msg>) {
        cx.after(LATE, Msg::Late);
    }

    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        let e = match m {
            Msg::Late => end("Nothing more in time"),
            Msg::Frames => {
                if let Err(why) = self.frames() {
                    end(&why);
                }
                self.refused.clear();
                // Where only a frame may go, the page may not.
                cx.web("page", WebDo::Run { id: 1, script: "location.href = '/frame-only'".into() });
                return cx.after(2.0, Msg::Leave);
            }
            Msg::Leave => {
                let shown = self.asked.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|a| a == "/shown/frame-only");
                if shown || self.refused != [WebAsk::Go(format!("{}frame-only", self.home))] {
                    end(&format!("The page went where only a frame may: {:?}", self.refused));
                }
                self.left = true;
                return self.go(cx);
            }
            Msg::Hung => {
                println!("The page tells it all.");
                return cx.quit();
            }
            Msg::Page(e) => e,
        };
        println!("  {e:?}");
        match e {
            WebEvent::Arrived(url) => {
                self.seen = url;
                if self.seen == self.hangs() {
                    cx.after(2.0, Msg::Hung);
                }
            }
            WebEvent::Loaded if self.seen != self.home => end(&format!("{} is there, but {} was said to be", self.home, self.seen)),
            WebEvent::Refused(what) => self.refused.push(what),
            WebEvent::Failed(why) => end(&why),
            WebEvent::Unreachable { .. } | WebEvent::Loaded if self.left => {
                let Some((url, why)) = self.ways.get(self.at) else { return };
                let wanted = match why {
                    Some(why) => WebEvent::Unreachable { url: url.clone(), why: why.clone() },
                    None => WebEvent::Loaded,
                };
                if e != wanted {
                    end(&format!("It should have been {wanted:?}"));
                }
                self.at += 1;
                self.go(cx);
            }
            WebEvent::Unreachable { .. } => end("The first page wasn't there"),
            // The frames in the frames come after it.
            WebEvent::Loaded if !self.there => {
                self.there = true;
                cx.after(3.0, Msg::Frames);
            }
            _ => {}
        }
    }

    fn view(&self, env: &Env) -> El<Msg> {
        let home = self.home.trim_end_matches('/').to_owned();
        let page = Web::url(&self.home).unseen(400.0, 300.0).allow(move |ask| match ask {
            WebAsk::Go(url) => url.strip_prefix(&home) == Some("/page-only"),
            WebAsk::Frame(url) => matches!(url.strip_prefix(&home), Some("/frame" | "/inner" | "/frame-only")),
            _ => false,
        });
        let page = web(page).key("page").label("Page").size(0.0, 0.0).on_web(Msg::Page);
        col().w_full().h_full().center().fill(env.theme.background).child(text("A page goes where nothing is.")).child(page)
    }

    fn prefers_x11(&self) -> bool {
        true
    }

    fn first_window(&self) -> Window {
        Window::new("", "Reach", 500.0, 200.0)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let server = TcpListener::bind("127.0.0.1:0")?;
    let home = format!("http://{}/", server.local_addr()?);
    let asked = Asked::default();
    let notes = asked.clone();
    std::thread::spawn(move || {
        for c in server.incoming().flatten() {
            let notes = notes.clone();
            std::thread::spawn(move || answer(c, &notes));
        }
    });
    let wrong = stranger()?;
    let ways = vec![
        (format!("https://localhost:{}/", wrong.1), Some(Unreached::Certificate)),
        ("http://nowhere.invalid/".to_owned(), Some(Unreached::NoSuchName)),
        (format!("http://127.0.0.1:{}/", free()?), Some(Unreached::Refused)),
        (home.clone(), None),
    ];
    everglass::run("Reach", Reach { home, asked, ways, at: 0, refused: Vec::new(), there: false, left: false, seen: String::new() })
}
