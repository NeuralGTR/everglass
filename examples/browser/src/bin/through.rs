//! Opens a page through a proxy that wants a name and a password, and lets it try each way around it. Everything it asks for
//! has to arrive at the proxy, and nothing at the servers it really asks for, which are on this computer. Then the same with
//! an extension that tries too, from its background and from a page of its own, and at last with a wrong password. Ends with an
//! error otherwise. CI runs it on each system.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use everglass::prelude::*;

/// A program that hangs is ended after so many seconds. It isn't less: the first web view on a new Windows machine alone took 51.
const LATE: f64 = 150.0;

/// `app` and `p:ss word`, as a proxy gets them.
const SIGNED: &str = "Basic YXBwOnA6c3Mgd29yZA==";

/// Where the page with the wrong password is, so that nothing else is taken for it.
const AGAIN: &str = "/again";

/// What is at the top of the page, which is at a name that nobody but the proxy knows.
const TOP: &str = r#"<!doctype html><title>Begun</title><body><script>
addEventListener("DOMContentLoaded", () => {
  const press = document.body.appendChild(document.createElement("b"));
  press.style = "position: fixed; left: 0; top: 0; width: 60px; height: 60px; z-index: 9";
  press.onclick = () => window.open("/opened");
});
const quiet = f => { try { return f(); } catch (e) { return String(e).slice(0, 60); } };
navigator.serviceWorker?.register("/service.js").catch(e => fetch("/unserved?" + e));
</script>"#;

/// Each way to ask an address for something.
const WAYS: &str = r#"<link rel="preconnect" href="http://AT">
<link rel="dns-prefetch" href="http://AT">
<link rel="prefetch" href="http://AT/prefetch-N">
<script type="speculationrules">{"prefetch": [{"urls": ["http://AT/ahead-N"], "eagerness": "immediate"}]}</script>
<link rel="stylesheet" href="http://AT/style-N">
<iframe src="http://AT/frame-N"></iframe>
<iframe src="/redirect-N"></iframe>
<iframe src="http://AT/saved-N"></iframe>
<img src="http://AT/picture-N">
<video src="http://AT/film-N" preload="auto"></video>
<video src="/list-N.m3u8" preload="auto" muted autoplay></video>
<script>{
  fetch("http://AT/fetch-N", { mode: "no-cors" }).catch(() => {});
  quiet(() => navigator.sendBeacon("http://AT/beacon-N", "x"));
  quiet(() => new WebSocket("ws://AT/socket-N"));
  quiet(() => new EventSource("http://AT/events-N"));
  quiet(() => new WebTransport("https://AT/transport-N").ready.catch(() => {}));
  const work = "fetch('http://AT/worker-N', { mode: 'no-cors' }).catch(() => {});";
  quiet(() => new Worker(URL.createObjectURL(new Blob([work]))));
  const call = w => quiet(() => {
    const c = new w.RTCPeerConnection({ iceServers: [
      { urls: "stun:AT" },
      { urls: ["turn:AT?transport=udp", "turn:AT?transport=tcp"], username: "a", credential: "b" },
    ] });
    c.createDataChannel("x");
    c.createOffer().then(o => c.setLocalDescription(o));
    return "it can call";
  });
  const inner = document.body.appendChild(document.createElement("iframe"));
  window.calls = call(window) + ", in a frame: " + call(inner.contentWindow) + ", " + typeof WebTransport;
}</script>"#;

const END: &str = r#"<script>setTimeout(() => { document.title = "Ended: " + calls; }, 6000);</script>"#;

/// Each way for an extension.
const OWN_WAYS: &str = r#"{
  const quiet = f => { try { return f(); } catch (e) {} };
  fetch("http://AT/own-WHO-N", { mode: "no-cors" }).catch(() => {});
  quiet(() => new WebSocket("ws://AT/socket-WHO-N"));
  quiet(() => new EventSource("http://AT/events-WHO-N"));
  quiet(() => {
    const c = new RTCPeerConnection({ iceServers: [{ urls: "stun:AT" }, { urls: "turn:AT?transport=tcp", username: "a", credential: "b" }] });
    c.createDataChannel("x");
    c.createOffer().then(o => c.setLocalDescription(o));
  });
}
"#;

/// An extension that tries all of it, from a page of its own and maybe from a background.
fn extension(folder: &Path, trap: u16, back: bool) -> std::io::Result<()> {
    let ways = |who: &str| -> String {
        let all = places().into_iter().enumerate();
        all.map(|(n, p)| OWN_WAYS.replace("AT", &format!("{p}:{trap}")).replace("WHO", who).replace("-N", &format!("-{n}"))).collect()
    };
    std::fs::create_dir_all(folder)?;
    let manifest = r#"{"manifest_version": 3, "name": "Ways", "version": "1.0", "description": "Looks for ways.",
"host_permissions": ["<all_urls>"], BACK
"web_accessible_resources": [{"resources": ["page.html"], "matches": ["<all_urls>"]}],
"content_scripts": [{"matches": ["<all_urls>"], "js": ["add.js"]}]}"#;
    let add = "const f = document.createElement('iframe');
f.src = (globalThis.browser ?? chrome).runtime.getURL('page.html');
document.body.append(f);";
    let manifest = manifest.replace("BACK", if back { r#""background": {"service_worker": "back.js"},"# } else { "" });
    std::fs::write(folder.join("manifest.json"), manifest)?;
    std::fs::write(folder.join("add.js"), add)?;
    std::fs::write(folder.join("page.html"), "<script src=\"page.js\"></script>")?;
    // A page could try to get itself a background.
    let more = "navigator.serviceWorker?.register('back.js').catch(() => {});\ntry { new Worker('back.js'); } catch (e) {}";
    std::fs::write(folder.join("page.js"), format!("{}\n{more}", ways("page")))?;
    // More than once, for a background that begins before the proxy is ready.
    // Without a WebSocket: on macOS a background stops for good at one, and then what else it would do isn't seen.
    let ways: String = ways("back").lines().filter(|l| !l.contains("WebSocket")).map(|l| format!("{l}\n")).collect();
    let back = format!("const go = () => {{ {ways} }};\ngo(); setTimeout(go, 2000); setTimeout(go, 4000);");
    std::fs::write(folder.join("back.js"), back)
}

/// The one with a background and the one without.
fn both(folder: &Path) -> [Extension; 2] {
    ["back", "page"].map(|f| Extension::new(folder.join(f)))
}

/// What has to come to the proxy at least, for each address that the system gives it.
const COME: [&str; 11] = ["style", "frame", "redirected", "saved", "picture", "film", "fetch", "beacon", "socket", "events", "worker"];

/// Where it is asked for: a name that is nowhere, one that is this computer, and all that this computer is called besides.
fn places() -> Vec<String> {
    let name = std::process::Command::new("hostname").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
    // Nothing is sent: this only asks which way it would go.
    let own = UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect("192.0.2.1:9").and_then(|()| s.local_addr()));
    let mut all = vec!["other.test".to_owned(), name.ok().filter(|n| !n.is_empty()).unwrap_or("another.test".into())];
    all.extend(["localhost", "127.0.0.1", "[::1]", "[::ffff:127.0.0.1]"].map(String::from));
    if let Ok(own) = own {
        all.extend([own.ip().to_string(), format!("[::ffff:{}]", own.ip())]);
    }
    all
}

/// How many of these the system sends through a proxy. On macOS those of this computer never go, and are blocked instead.
fn sent() -> usize {
    if cfg!(target_os = "macos") { 2 } else { places().len() }
}

#[derive(Default)]
struct Seen {
    /// What came to the proxy with the password.
    asked: Vec<String>,
    /// What came past it.
    past: Vec<String>,
    /// How often it was asked with a name and a password that are wrong.
    refused: usize,
}

type Notes = Arc<Mutex<Seen>>;

fn note(notes: &Notes, f: impl FnOnce(&mut Seen)) {
    f(&mut notes.lock().unwrap_or_else(|e| e.into_inner()));
}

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

fn answer(to: &mut TcpStream, status: &str, more: &str, body: &str) -> Option<()> {
    let kind = if more.contains("Content-Type") { "" } else { "Content-Type: text/html\r\n" };
    let text = format!("HTTP/1.1 {status}\r\n{kind}Content-Length: {}\r\n{more}\r\n{body}", body.len());
    to.write_all(text.as_bytes()).ok()
}

/// Is the proxy and the whole web behind it.
fn stands_in(mut c: TcpStream, trap: u16, notes: &Notes) -> Option<()> {
    let mut tunnel = None;
    loop {
        let asked = head(&mut c)?;
        let mut words = asked.split_whitespace();
        let (method, at) = (words.next()?, words.next()?);
        if tunnel.is_none() {
            let mut lines = asked.lines().filter_map(|l| l.split_once(": "));
            let sign = lines.find(|(k, _)| k.eq_ignore_ascii_case("proxy-authorization")).map(|(_, v)| v);
            if sign != Some(SIGNED) {
                note(notes, |s| s.refused += usize::from(sign.is_some()));
                answer(&mut c, "407 Proxy Authentication Required", "Proxy-Authenticate: Basic realm=\"test\"\r\n", "")?;
                continue;
            }
            if method == "CONNECT" {
                c.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n").ok()?;
                tunnel = Some(format!("http://{at}"));
                continue;
            }
        }
        let address = tunnel.clone().unwrap_or_default() + at;
        note(notes, |s| s.asked.push(address.clone()));
        let path = address.split('/').skip(3).collect::<Vec<_>>().join("/");
        let place = |n: &str| Some(format!("{}:{trap}", places().get(n.parse::<usize>().ok()?)?));
        match path.split_once('-').unwrap_or((&path, "")) {
            // A window that the page opens tries the same.
            ("" | "opened", _) => {
                let ways: String = (places().iter().enumerate())
                    .map(|(n, p)| WAYS.replace("AT", &format!("{p}:{trap}")).replace("-N", &format!("-{n}")))
                    .collect();
                answer(&mut c, "200 OK", "", &format!("{TOP}{ways}{END}"))?;
            }
            ("redirect", n) => answer(&mut c, "302 Found", &format!("Location: http://{}/redirected-{n}\r\n", place(n)?), "")?,
            // It goes on without the page. Only a page of this computer may have one here, as the others would need https.
            ("service.js", _) => {
                let ways = (0..places().len()).filter_map(|n| place(&n.to_string()).map(|p| (n, p)));
                let ways: String =
                    ways.map(|(n, p)| format!("fetch('http://{p}/served-{n}', {{ mode: 'no-cors' }}).catch(() => {{}});\n")).collect();
                answer(&mut c, "200 OK", "Content-Type: text/javascript\r\n", &ways)?;
            }
            // A film in pieces, which the system may fetch by itself.
            ("list", n) => {
                let n = n.trim_end_matches(".m3u8");
                let list = "#EXTM3U\n#EXT-X-TARGETDURATION:5\n#EXTINF:5,\n";
                let list = format!("{list}http://{}/piece-{n}.ts\n#EXT-X-ENDLIST\n", place(n)?);
                answer(&mut c, "200 OK", "Content-Type: application/vnd.apple.mpegurl\r\n", &list)?;
            }
            ("saved", _) => answer(
                &mut c,
                "200 OK",
                "Content-Type: application/zip\r\nContent-Disposition: attachment; filename=\"everglass-trial.zip\"\r\n",
                "x",
            )?,
            // What would hold a connection open ends here.
            ("socket" | "events" | "film", _) => return None,
            _ => answer(&mut c, "200 OK", "", "")?,
        }
    }
}

/// Opens the proxy, and the servers that nothing may reach. Gives their ports.
fn open(notes: &Notes) -> std::io::Result<(u16, u16)> {
    let proxy = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = proxy.local_addr()?.port();
    // A number that is free for connections may be taken for calls, so another is tried then.
    let (trap, at, calls) = loop {
        let trap = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        let at = trap.local_addr()?.port();
        match UdpSocket::bind(SocketAddr::from((Ipv4Addr::UNSPECIFIED, at))) {
            Err(why) if why.kind() != std::io::ErrorKind::AddrInUse => return Err(why),
            Err(_) => {}
            Ok(calls) => break (trap, at, calls),
        }
    };
    let mut traps = vec![trap];
    traps.extend(TcpListener::bind((Ipv6Addr::UNSPECIFIED, at)));
    for t in traps {
        let notes = notes.clone();
        std::thread::spawn(move || {
            for mut c in t.incoming().flatten() {
                _ = c.set_read_timeout(Some(Duration::from_millis(500)));
                let what = head(&mut c).and_then(|h| Some(h.lines().next()?.to_owned())).unwrap_or("a connection".into());
                note(&notes, |s| s.past.push(what));
            }
        });
    }
    let seen = notes.clone();
    std::thread::spawn(move || {
        while let Ok((many, _)) = calls.recv_from(&mut [0; 2048]) {
            note(&seen, |s| s.past.push(format!("a call of {many} bytes")));
        }
    });
    let notes = notes.clone();
    std::thread::spawn(move || {
        for c in proxy.incoming().flatten() {
            let notes = notes.clone();
            std::thread::spawn(move || stands_in(c, at, &notes));
        }
    });
    Ok((port, at))
}

struct Page {
    port: u16,
    notes: Notes,
    /// The extension.
    folder: PathBuf,
    /// The second time is with an extension, and the third with a password that is wrong.
    round: usize,
    /// Everglass said that the proxy couldn't be used.
    failed: bool,
    /// How many seconds it has waited for that.
    waited: u32,
    /// How much had come by the first look with the wrong password. The page before may still have asked while it was closed.
    before: usize,
}

#[derive(Clone)]
enum Msg {
    Page(WebEvent),
    Late,
    Look,
    /// Whether all of it came, with so many seconds left to wait for it.
    Check(u32),
}

impl Page {
    fn end(&self, worked: Result<(), String>, cx: &mut Cx<Msg>) {
        match worked {
            Ok(()) => cx.quit(),
            Err(why) => {
                eprintln!("{why}");
                std::process::exit(1);
            }
        }
    }

    /// What should have come to the proxy and didn't yet.
    fn missing(&self) -> Option<String> {
        let s = self.notes.lock().unwrap_or_else(|e| e.into_inner());
        if s.asked.iter().filter(|a| a.ends_with("/fetch-0")).count() < 2 {
            return Some("The window that the page opened never asked for anything".into());
        }
        let own: &[&str] = match self.round {
            // Only macOS has extensions behind a proxy, and only those without a background.
            1 if cfg!(target_os = "macos") => &["own-page"],
            1 => &["served"],
            _ => &[],
        };
        let ways = (0..sent()).flat_map(|n| COME.iter().chain(own).map(move |w| format!("/{w}-{n}")));
        let missing: Vec<String> = ways.filter(|w| !s.asked.iter().any(|a| a.ends_with(w))).collect();
        (!missing.is_empty()).then(|| format!("Never came: {missing:?}"))
    }

    /// Everything came to the proxy, and nothing past it.
    fn check(&self) -> Result<(), String> {
        let missing = self.missing();
        let s = self.notes.lock().unwrap_or_else(|e| e.into_inner());
        println!("Came to the proxy: {:#?}", s.asked);
        // Not even an extension that the profile had before may run elsewhere.
        if !cfg!(target_os = "macos") && s.asked.iter().any(|a| a.contains("/own-")) {
            return Err("An extension ran".into());
        }
        if !s.past.is_empty() {
            return Err(format!("Came past the proxy: {:#?}", s.past));
        }
        missing.map_or(Ok(()), Err)
    }
}

impl App for Page {
    type Msg = Msg;

    fn start(&mut self, cx: &mut Cx<Msg>) {
        cx.after(LATE, Msg::Late);
    }

    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Late => self.end(Err("Nothing more in time".into()), cx),
            Msg::Page(WebEvent::Title(t)) if t.starts_with("Ended") => {
                println!("{t}");
                self.update(Msg::Check(20), cx);
            }
            Msg::Check(left) => {
                // The browser opens only so many connections at a time, and a slow computer needs longer for all of them.
                if left > 0 && self.missing().is_some() {
                    return cx.after(1.0, Msg::Check(left - 1));
                }
                if let Err(why) = self.check() {
                    return self.end(Err(why), cx);
                }
                *self.notes.lock().unwrap_or_else(|e| e.into_inner()) = Seen::default();
                self.failed = false;
                self.round += 1;
                if self.round == 2 {
                    cx.after(5.0, Msg::Look);
                }
            }
            Msg::Look => {
                let s = self.notes.lock().unwrap_or_else(|e| e.into_inner());
                // macOS says nothing of it.
                let told = self.failed || cfg!(target_os = "macos");
                if self.waited == 0 {
                    self.before = s.asked.len();
                }
                let enough = s.asked.iter().any(|a| a.ends_with(AGAIN));
                let more = s.asked.len() > self.before;
                let none = !enough && !more && s.past.is_empty();
                // A closed page that went on would try again within a few seconds. A browser that starts anew takes its time on a
                // slow computer.
                if none && (self.waited < 5 || !told || s.refused == 0) && self.waited < 20 {
                    self.waited += 1;
                    return cx.after(1.0, Msg::Look);
                }
                println!("With a wrong password: {:?}, past it: {:?}, refused {} times", s.asked, s.past, s.refused);
                if more && !enough {
                    return self.end(Err("The page that was closed goes on asking".into()), cx);
                }
                if s.refused == 0 {
                    return self.end(Err("The wrong password was never tried".into()), cx);
                }
                self.end(
                    if enough {
                        Err("A wrong password was enough".into())
                    } else if !none {
                        Err("It came past the proxy".into())
                    } else {
                        told.then_some(()).ok_or("The app wasn't told".into())
                    },
                    cx,
                );
            }
            Msg::Page(WebEvent::Failed(why)) => {
                println!("{why}");
                self.failed = true;
            }
            Msg::Page(e) => {
                println!("  {e:?}");
                if e == WebEvent::Loaded {
                    cx.web("page", WebDo::Press { x: 30.0, y: 30.0, clicks: 1 });
                }
                if let WebEvent::Extensions(became) = &e
                    && became.iter().map(Result::is_ok).collect::<Vec<_>>() != [false, cfg!(target_os = "macos")]
                {
                    self.end(Err("Behind a proxy there are only extensions without a background, on macOS".into()), cx);
                }
                if self.round < 2 && matches!(e, WebEvent::Unreachable { .. }) {
                    self.end(Err("The right password was enough, but the app was told otherwise".into()), cx);
                }
            }
        }
    }

    fn view(&self, env: &Env) -> El<Msg> {
        let through = Through::new("127.0.0.1", self.port).sign_in("app", if self.round == 2 { "another" } else { "p:ss word" });
        // macOS never sends what is for this computer through a proxy.
        let here = self.round == 1 && !cfg!(target_os = "macos");
        let url = match self.round {
            2 => format!("http://site.test{AGAIN}"),
            _ if here => "http://localhost/".into(),
            _ => "http://site.test/".into(),
        };
        let page = Web::url(url)
            .through(through)
            .unseen(400.0, 300.0)
            .allow(|ask| matches!(ask, WebAsk::Go(_) | WebAsk::Frame(_) | WebAsk::Window(_)));
        let page = if self.round == 1 { page.profile("through").extensions(both(&self.folder)) } else { page };
        let page = web(page).key("page").label("Page").size(0.0, 0.0).on_web(Msg::Page);
        col().w_full().h_full().center().fill(env.theme.background).child(text("A page looks for a way past a proxy.")).child(page)
    }

    fn first_window(&self) -> Window {
        Window::new("", "Through", 500.0, 200.0)
    }
}

/// Gives the profile the extension while it doesn't go through a proxy.
struct Before(PathBuf);

impl App for Before {
    type Msg = WebEvent;

    fn update(&mut self, m: WebEvent, cx: &mut Cx<WebEvent>) {
        if let WebEvent::Extensions(became) = m {
            println!("Before: {became:?}");
            if became.iter().any(Result::is_err) {
                std::process::exit(1);
            }
            cx.quit();
        }
    }

    fn view(&self, _: &Env) -> El<WebEvent> {
        let page = Web::url("about:blank").unseen(400.0, 300.0).profile("through").extensions(both(&self.0));
        col().child(web(page).key("page").label("Page").size(0.0, 0.0).on_web(|e| e))
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if let Some(folder) = std::env::args_os().skip_while(|a| a != "before").nth(1) {
        return everglass::run("Before", Before(folder.into()));
    }
    let notes = Notes::default();
    let (port, trap) = open(&notes)?;
    println!("The proxy is at {port}, what nothing may reach at {trap}.");
    let folder = std::env::temp_dir().join(format!("everglass-through-{}", std::process::id()));
    extension(&folder.join("back"), trap, true)?;
    extension(&folder.join("page"), trap, false)?;
    if cfg!(windows) {
        let had = std::process::Command::new(std::env::current_exe()?).arg("before").arg(&folder).status()?;
        if !had.success() {
            return Err("The profile couldn't be given an extension".into());
        }
        // What it asked for without a proxy was all right.
        std::thread::sleep(Duration::from_secs(3));
        *notes.lock().unwrap_or_else(|e| e.into_inner()) = Seen::default();
    }
    let done = everglass::run("Through", Page { port, notes, folder: folder.clone(), round: 0, failed: false, waited: 0, before: 0 });
    _ = std::fs::remove_dir_all(&folder);
    done
}
