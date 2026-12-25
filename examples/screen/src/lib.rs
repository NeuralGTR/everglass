//! Shows the picture of another program, and gives it the mouse and the keyboard. The other program may hang or die: this
//! one goes on.

pub mod other;
mod words;

use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

use everglass::prelude::*;
use everglass::{Feed, Rect};

pub struct Screen {
    program: PathBuf,
    live: Live,
    /// What the other program is told goes through here.
    to: SyncSender<String>,
    child: Rc<RefCell<Option<Child>>>,
    ended: Option<String>,
}

#[derive(Clone)]
pub enum Msg {
    Ended(String),
    Again,
    Kill,
    Leave,
}

impl Screen {
    /// Starts this program with `--draw`.
    pub fn with(program: PathBuf) -> Self {
        let (live, to, child) = start(&program);
        Self { program, live, to, child: Rc::new(RefCell::new(child)), ended: None }
    }

    fn kill(&self) {
        if let Some(mut c) = self.child.borrow_mut().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.kill();
    }
}

fn start(program: &PathBuf) -> (Live, SyncSender<String>, Option<Child>) {
    let (live, feed) = Live::new();
    // A program that hangs reads nothing. Then this fills up, and what comes after is dropped.
    let (to, from) = sync_channel(1000);
    let child = Command::new(program).arg("--draw").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            feed.end(format!("It can't be started: {e}"));
            return (live, to, None);
        }
    };
    if let Some(stdin) = child.stdin.take() {
        std::thread::spawn(move || pass_on(&from, stdin));
    }
    if let Some(words) = child.stderr.take() {
        let feed = feed.clone();
        std::thread::spawn(move || listen(&feed, BufReader::new(words)));
    }
    if let Some(pictures) = child.stdout.take() {
        std::thread::spawn(move || feed.read(pictures));
    }
    (live, to, Some(child))
}

/// Writing waits while the other program doesn't read, so it has a thread of its own.
fn pass_on(from: &Receiver<String>, mut to: impl Write) {
    for line in from {
        if writeln!(to, "{line}").and_then(|()| to.flush()).is_err() {
            return;
        }
    }
}

/// What it says beside its pictures: `caret 1 2 3 4`, `caret`, `pointer hand` and `say …`. Anything else is left out.
fn listen(feed: &Feed, from: impl BufRead) {
    for line in from.lines().map_while(Result::ok) {
        let (what, rest) = line.split_once(' ').unwrap_or((&line, ""));
        match what {
            "caret" => {
                let n: Vec<f64> = rest.split(' ').filter_map(|n| n.parse().ok()).collect();
                feed.caret(if let [x0, y0, x1, y1] = n[..] { Some(Rect::new(x0, y0, x1, y1)) } else { None });
            }
            "pointer" => {
                feed.point(match rest {
                    "hand" => Pointer::Hand,
                    "text" => Pointer::Text,
                    _ => Pointer::Arrow,
                });
            }
            "say" => {
                feed.say(rest);
            }
            _ => {}
        }
    }
}

impl App for Screen {
    type Msg = Msg;

    fn update(&mut self, m: Msg, cx: &mut Cx<Msg>) {
        match m {
            Msg::Ended(why) => self.ended = Some(why),
            Msg::Kill => self.kill(),
            Msg::Again => {
                self.kill();
                let (live, to, child) = start(&self.program);
                (self.live, self.to, self.ended) = (live, to, None);
                *self.child.borrow_mut() = child;
                cx.focus("page");
            }
            Msg::Leave => cx.focus("again"),
        }
    }

    fn view(&self, env: &Env) -> El<Msg> {
        let t = &env.theme;
        let to = self.to.clone();
        let page = live_view(&self.live)
            .key("page")
            .label("The other program")
            .grow()
            .focus_border(t.accent)
            .on_key(|k, m| (*k == Key::Tab && m.ctrl).then_some(Msg::Leave))
            .on_live(move |e| {
                if let LiveEvent::Ended(why) = e {
                    return Some(Msg::Ended(why));
                }
                // Whether it still listens is seen by its pictures.
                let _ = words::write(&e).map(|line| to.try_send(line));
                None
            });
        let state = self.ended.as_ref().map_or("Control and Tab leave the picture.", |why| why.as_str());
        let bar = row()
            .gap(8.0)
            .p(12.0)
            .center()
            .child(text(state).key("state").color(t.muted).grow())
            .child(ui::button(t, "Kill it", Msg::Kill).key("kill"))
            .child(ui::button(t, "Start again", Msg::Again).key("again"));
        col().fill(t.background).child(page).child(bar)
    }
}
